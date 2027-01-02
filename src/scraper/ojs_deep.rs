//! 5-point OJS deep crawler with a hard wall-clock deadline and SQLite cache write-back.

use crate::cache::{with_cache, SharedCache};
use crate::config::{
    APC_UNKNOWN, CACHE_VERSION, CHECK_FAILED_LABEL, DEAD_LINK_TEXT, INFO_NOT_FOUND,
    OJS_HARD_TIMEOUT_MS, OJS_PER_REQ_TIMEOUT_MS, RATE_LIMITED_LABEL, TIMEOUT_APC_LABEL,
};
use crate::models::JournalRecord;
use crate::parser::{apc, contact, focus, heuristics, month};
use crate::scraper::dedup::normalize_ojs_root_url;
use crate::scraper::{
    apc_label_for_fetch, net_guard, net_guard::BLOCKED_ADDRESS, safe_fetch_html_with_budget,
    safe_fetch_pdf_bytes, sanitize_publisher_name, DomainBreaker, FetchOutcome,
};
use futures_util::stream::{FuturesOrdered, StreamExt};
use once_cell::sync::Lazy;
use regex::Regex;
use scraper::{Html, Selector};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use url::Url;

static RE_OAI_DATE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)<datestamp>\s*(20\d{2})").expect("valid regex"));
static RE_FEED_ENTRY: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?is)<(?:entry|item)\b.*?</(?:entry|item)>").expect("valid regex"));
static RE_FEED_DATE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)<(?:updated|published|pubDate|dc:date)>[^<]*?\b(20\d{2})\b")
        .expect("valid regex")
});

/// Extract the latest publication/issue year from standard OAI-PMH XML response.
pub fn extract_year_from_oai_xml(xml: &str) -> Option<u16> {
    let current_year = month::current_local_year();
    let mut years = Vec::new();
    for cap in RE_OAI_DATE.captures_iter(xml) {
        if let Some(m) = cap.get(1) {
            if let Ok(y) = m.as_str().parse::<u16>() {
                if (2005..=current_year).contains(&y) {
                    years.push(y);
                }
            }
        }
    }
    years.into_iter().max()
}

/// Extract the latest publication/issue year from standard Atom or RSS feed XML response.
/// Reads dates only inside `<entry>` or `<item>` blocks so feed-level `<updated>` is ignored.
pub fn extract_year_from_feed_xml(xml: &str) -> Option<u16> {
    let max_y = month::current_local_year();
    let mut years = Vec::new();
    for block in RE_FEED_ENTRY.find_iter(xml) {
        for cap in RE_FEED_DATE.captures_iter(block.as_str()) {
            if let Some(y) = cap.get(1).and_then(|m| m.as_str().parse::<u16>().ok()) {
                if (2005..=max_y).contains(&y) {
                    years.push(y);
                }
            }
        }
    }
    years.into_iter().max()
}

/// Normalize an OJS URL to its journal home root by stripping 404-prone sub-paths
/// such as `/PublicationFees`, `/about/submissions`, `/about/editorialPolicies`, or `/issue/current`.
pub fn normalize_journal_home_url(raw: &str) -> String {
    let base = normalize_ojs_root_url(raw);
    if base.is_empty() || !base.starts_with("http") {
        return base;
    }
    let Ok(mut u) = Url::parse(&base) else {
        return base;
    };
    let segments: Vec<&str> = u.path().split('/').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() {
        return base;
    }

    let cut_idx = segments.iter().position(|seg| {
        let low = seg.to_ascii_lowercase();
        matches!(
            low.as_str(),
            "about"
                | "publicationfees"
                | "publication-fees"
                | "publicationfee"
                | "publication-fee"
                | "author-fees"
                | "authorfees"
                | "fees"
                | "issue"
                | "article"
                | "announcement"
                | "user"
                | "search"
                | "login"
        )
    });

    if let Some(idx) = cut_idx {
        let kept = &segments[..idx];
        let new_path = if kept.is_empty() {
            String::new()
        } else {
            format!("/{}", kept.join("/"))
        };
        u.set_path(&new_path);
        return normalize_ojs_root_url(u.as_str());
    }

    base
}

#[derive(Debug, Default)]
struct HtmlMeta {
    title: String,
    publisher: String,
    issn: String,
    eissn: String,
    emails: Vec<String>,
    subjects: Vec<String>,
    issue_dates: Vec<String>,
}

fn extract_html_meta(html: &str) -> HtmlMeta {
    let doc = Html::parse_document(html);
    let mut meta = HtmlMeta::default();
    if let Ok(sel) = Selector::parse("meta") {
        for m in doc.select(&sel) {
            let name = m
                .value()
                .attr("name")
                .or_else(|| m.value().attr("property"))
                .unwrap_or("")
                .to_ascii_lowercase();
            let content = m.value().attr("content").unwrap_or("").trim();
            if content.is_empty() {
                continue;
            }
            if matches!(
                name.as_str(),
                "citation_journal_title" | "og:site_name" | "dc.source"
            ) && meta.title.is_empty()
            {
                meta.title = content.to_string();
            } else if matches!(name.as_str(), "dc.publisher" | "citation_publisher")
                && meta.publisher.is_empty()
            {
                meta.publisher = sanitize_publisher_name(content);
            } else if matches!(
                name.as_str(),
                "citation_publication_date" | "citation_date" | "dc.date.issued"
            ) {
                meta.issue_dates.push(content.to_string());
            } else if matches!(
                name.as_str(),
                "citation_issn" | "dc.source.issn" | "dc.identifier.issn" | "prism.issn"
            ) {
                let digits: String = content
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .collect::<String>()
                    .to_ascii_uppercase();
                if digits.len() == 8 {
                    let norm = format!("{}-{}", &digits[..4], &digits[4..]);
                    if meta.issn.is_empty() {
                        meta.issn = norm;
                    } else if meta.eissn.is_empty() && norm != meta.issn {
                        meta.eissn = norm;
                    }
                }
            } else if matches!(name.as_str(), "citation_eissn" | "prism.eissn") {
                let digits: String = content
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .collect::<String>()
                    .to_ascii_uppercase();
                if digits.len() == 8 {
                    meta.eissn = format!("{}-{}", &digits[..4], &digits[4..]);
                }
            } else if matches!(
                name.as_str(),
                "dc.subject" | "keywords" | "citation_keywords" | "dc.subject.classification"
            ) {
                meta.subjects.push(content.to_string());
            } else if (name.contains("email") || content.contains('@')) && content.contains('@') {
                meta.emails.push(content.to_ascii_lowercase());
            }
        }
    }
    if meta.title.is_empty() {
        if let Ok(sel) = Selector::parse("title") {
            if let Some(el) = doc.select(&sel).next() {
                let t = el.text().collect::<Vec<_>>().join(" ").trim().to_string();
                let clean = t
                    .split(['|', '»', '—'])
                    .next_back()
                    .unwrap_or(&t)
                    .trim()
                    .to_string();
                if clean.len() >= 4 {
                    meta.title = clean;
                }
            }
        }
    }
    meta
}

static RE_FEE_NAME: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)\b(?:apcs?|fees?|charges?)\b|\b(?:author|publication|publishing|processing|article)s?[\s\-]*(?:fee|charge)s?\b|biaya",
    )
    .expect("valid regex")
});

/// 0: the link names a fee page. 1: a page that may state a fee. `None`: anything else, such as
/// feeds ("WebFeed"), article titles, and foreign sites whose address happens to contain a keyword.
fn fee_link_rank(text: &str, url: &Url, base: &Url) -> Option<u8> {
    let path = url.path().to_ascii_lowercase();
    if ["/article/", "/gateway/", "/issue/", "/user/", "/login"]
        .iter()
        .any(|p| path.contains(p))
    {
        return None;
    }
    let page = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let named = page == "af" || RE_FEE_NAME.is_match(&page.replace('_', " ")) || {
        RE_FEE_NAME.is_match(text)
    };
    let host = |u: &Url| {
        let h = u.host_str().unwrap_or("").to_ascii_lowercase();
        h.trim_start_matches("www.").to_string()
    };
    if host(url) != host(base) {
        return named.then_some(1);
    }
    if named && !path.contains("/announcement") {
        return Some(0);
    }
    let related = [
        "payment",
        "tarif",
        "custom-",
        "editorialpolicies",
        "editorial-policies",
    ];
    (named || related.iter().any(|k| path.contains(k) || text.contains(k))).then_some(1)
}

fn discover_ojs_links(
    html: &str,
    clean_base: &str,
) -> (Vec<String>, Vec<String>, Vec<String>, Vec<String>) {
    let doc = Html::parse_document(html);
    let Ok(base_url) = Url::parse(&format!("{clean_base}/")) else {
        return (vec![], vec![], vec![], vec![]);
    };
    let mut ranked_fee_links: Vec<(u8, String)> = Vec::new();
    let mut contact_links = Vec::new();
    let mut scope_links = Vec::new();
    let mut archive_links = Vec::new();

    let Ok(sel) = Selector::parse(
        "nav a, .navbar a, #navMenu a, #navigation a, .pkp_navigation_primary a, #sidebar a, .block a, header a, footer a, a[href]",
    ) else {
        return (vec![], vec![], vec![], vec![]);
    };

    for a in doc.select(&sel) {
        let Some(href) = a.value().attr("href") else {
            continue;
        };
        let h_trim = href.trim();
        let h_low = h_trim.to_ascii_lowercase();
        if h_trim.is_empty()
            || [".pdf", ".doc", ".docx", ".jpg", ".png", ".zip", ".xml"]
                .iter()
                .any(|ext| h_low.ends_with(ext))
        {
            continue;
        }
        let Ok(joined) = base_url.join(h_trim) else {
            continue;
        };
        let full = joined.to_string();
        if !full.starts_with("http") || full.contains("kemdiktisaintek") {
            continue;
        }
        let txt = a.text().collect::<Vec<_>>().join(" ").to_ascii_lowercase();

        if let Some(rank) = fee_link_rank(&txt, &joined, &base_url) {
            let mut page = joined.clone();
            page.set_fragment(None);
            let page = page.to_string();
            match ranked_fee_links.iter_mut().find(|(_, u)| *u == page) {
                Some((known, _)) => *known = rank.min(*known),
                None => ranked_fee_links.push((rank, page)),
            }
        }
        if [
            "contact",
            "kontak",
            "hubungi",
            "about",
            "editorial team",
            "editorialteam",
            "dewan redaksi",
        ]
        .iter()
        .any(|k| txt.contains(k) || h_low.contains(k))
            && !contact_links.contains(&full)
        {
            contact_links.push(full.clone());
        }
        if ["focus", "scope", "ruang lingkup", "editorialpolicies"]
            .iter()
            .any(|k| txt.contains(k) || h_low.contains(k))
            && !scope_links.contains(&full)
        {
            scope_links.push(full.clone());
        }
        if [
            "issue/archive",
            "archive",
            "arsip",
            "terbitan",
            "past issues",
        ]
        .iter()
        .any(|k| txt.contains(k) || h_low.contains(k))
            && !archive_links.contains(&full)
        {
            archive_links.push(full);
        }
    }

    ranked_fee_links.sort_by_key(|(rank, _)| *rank);
    let fee_links = ranked_fee_links.into_iter().map(|(_, u)| u).collect();
    (fee_links, contact_links, scope_links, archive_links)
}

/// Discover same-domain/linked `.pdf` documents likely containing author fees or APC decrees.
fn discover_ojs_pdf_fee_links(html: &str, clean_base: &str) -> Vec<String> {
    let doc = Html::parse_document(html);
    let Ok(base_url) = Url::parse(&format!("{clean_base}/")) else {
        return Vec::new();
    };
    let Ok(sel) = Selector::parse("a[href]") else {
        return Vec::new();
    };
    let mut pdfs = Vec::new();
    for a in doc.select(&sel) {
        let Some(href) = a.value().attr("href") else {
            continue;
        };
        let h_trim = href.trim();
        let h_low = h_trim.to_ascii_lowercase();
        let path_part = h_low.split(['?', '#']).next().unwrap_or("");
        if !path_part.ends_with(".pdf") && !h_low.contains("/article/download/") {
            continue;
        }
        let txt = a.text().collect::<Vec<_>>().join(" ").to_ascii_lowercase();
        if ![
            "fee",
            "apc",
            "biaya",
            "tarif",
            "charge",
            "payment",
            "author",
            "ketentuan",
            "sk ",
            "sk-",
            "sk_",
        ]
        .iter()
        .any(|k| txt.contains(k) || h_low.contains(k))
        {
            continue;
        }
        if let Ok(joined) = base_url.join(h_trim) {
            let full = joined.to_string();
            if full.starts_with("http") && !pdfs.contains(&full) {
                pdfs.push(full);
                if pdfs.len() >= 2 {
                    break;
                }
            }
        }
    }
    pdfs
}

type YearReader = fn(&str) -> Option<u16>;

fn has_complete_core_data(rec: &JournalRecord) -> bool {
    let has_paid_apc = rec.apc_category() == "paid";
    let has_contact = !rec.email.trim().is_empty() || !rec.phone.trim().is_empty();
    let has_months = !rec.publish_month_nums.is_empty();
    let has_year = rec.last_issue_year.is_some();
    has_paid_apc && has_contact && has_months && has_year
}

/// Apply parsed APC enforcing **Paid Always Beats Free** across multiple OJS pages.
fn apply_apc_with_paid_priority(
    rec: &mut JournalRecord,
    parsed_apc: apc::ApcParsed,
    evidence: String,
) {
    match parsed_apc {
        apc::ApcParsed::Paid {
            currency,
            display,
            amount_idr,
            raw_amount,
        } => {
            let numeric = (amount_idr > 0).then_some(amount_idr as u64);
            let clean_disp = crate::models::format_apc_unified(
                "paid",
                numeric,
                &display,
                crate::models::DisplayCurrency::Idr,
                crate::config::USD_TO_IDR_RATE,
            );
            rec.apc_status = clean_disp.clone();
            rec.publication_fee = clean_disp;
            rec.fee_currency = currency;
            rec.fee_amount = raw_amount;
            rec.publication_fee_idr = Some(amount_idr);
            rec.apc_idr_numeric = numeric;
            if !evidence.is_empty() {
                let (conf, snip) = heuristics::score_apc_confidence(&evidence, 0);
                rec.apc_confidence = conf;
                if !snip.is_empty() {
                    rec.apc_evidence_snippet = snip;
                }
                rec.apc_evidence = evidence;
            }
        }
        apc::ApcParsed::Free => {
            // Never overwrite an already-detected Paid APC with Free
            if rec.apc_category() != "paid"
                && (rec.apc_status.is_empty()
                    || rec.apc_status == APC_UNKNOWN
                    || rec.apc_status == INFO_NOT_FOUND
                    || rec.apc_status == TIMEOUT_APC_LABEL
                    || rec.apc_status == RATE_LIMITED_LABEL)
            {
                rec.apc_status = "Gratis (Rp 0)".to_string();
                rec.publication_fee = "Rp 0".to_string();
                rec.fee_currency = "IDR".to_string();
                rec.fee_amount = "0".to_string();
                rec.publication_fee_idr = Some(0);
                rec.apc_idr_numeric = Some(0);
                if !evidence.is_empty() {
                    let (conf, snip) = heuristics::score_apc_confidence(&evidence, 0);
                    rec.apc_confidence = conf;
                    if !snip.is_empty() {
                        rec.apc_evidence_snippet = snip;
                    }
                    rec.apc_evidence = evidence;
                }
            }
        }
        apc::ApcParsed::Unknown => {}
    }
}

/// Store a detected submission fee; a paid amount replaces an earlier free statement.
fn apply_submission_fee(rec: &mut JournalRecord, found: apc::ApcParsed) {
    if rec.submission_fee_idr.unwrap_or(0) > 0 {
        return;
    }
    match found {
        apc::ApcParsed::Paid {
            currency,
            amount_idr,
            raw_amount,
            ..
        } => {
            rec.submission_fee_idr = u64::try_from(amount_idr).ok();
            rec.submission_fee_currency = currency;
            rec.submission_fee_amount = raw_amount;
        }
        apc::ApcParsed::Free => rec.submission_fee_idr = Some(0),
        apc::ApcParsed::Unknown => {}
    }
}

fn update_max_year(rec: &mut JournalRecord, texts: &[String]) {
    let max_cur = month::current_local_year();
    if let Some(y) = month::extract_max_issue_year(texts, max_cur) {
        rec.last_issue_year = Some(rec.last_issue_year.map_or(y, |cur| cur.max(y)));
    }
}

fn append_source_note(rec: &mut JournalRecord, note: &str) {
    if rec.data_source_note.contains(note) {
        return;
    }
    if rec.data_source_note.trim().is_empty() {
        rec.data_source_note = note.to_string();
    } else {
        rec.data_source_note = format!("{} | {note}", rec.data_source_note);
    }
}

/// Check whether a headless-rendered DOM is still a Cloudflare / bot challenge page.
pub fn rendered_dom_is_challenge(dom: &str) -> bool {
    crate::scraper::is_cloudflare_response(403, "", dom)
}

/// Downgrade OCR-derived Free APC results to Unknown so noisy OCR digits cannot assert free fees.
pub fn accept_ocr_apc(parsed: apc::ApcParsed, via_ocr: bool) -> apc::ApcParsed {
    if via_ocr && matches!(parsed, apc::ApcParsed::Free) {
        apc::ApcParsed::Unknown
    } else {
        parsed
    }
}

fn absorb_page(
    rec: &mut JournalRecord,
    page_url: &str,
    html: &str,
    is_homepage: bool,
    agg_text: &mut String,
    archive_hints: &mut Vec<String>,
    broken_archive: &mut bool,
) {
    let plain = focus::sanitize_html_text(html);
    if agg_text.len() < 12000 {
        agg_text.push('\n');
        agg_text.push_str(&plain.chars().take(3500).collect::<String>());
    }

    if html.to_ascii_lowercase().contains("navigation.archives") {
        *broken_archive = true;
    }

    let meta = extract_html_meta(html);
    if rec.risk_warning.is_none() && (!meta.issn.is_empty() || !meta.eissn.is_empty()) {
        rec.risk_warning = heuristics::evaluate_journal_risk(
            rec,
            &plain,
            (!meta.issn.is_empty()).then_some(meta.issn.as_str()),
            (!meta.eissn.is_empty()).then_some(meta.eissn.as_str()),
        );
    }
    if rec.title.trim().is_empty() && !meta.title.is_empty() {
        rec.title = meta.title;
    }
    if rec.publisher.trim().is_empty() && !meta.publisher.is_empty() {
        rec.publisher = meta.publisher;
    }
    if rec.editor_in_chief.is_none() {
        rec.editor_in_chief = heuristics::extract_editor_in_chief(html);
    }
    if (rec.issn.is_empty() || rec.issn == INFO_NOT_FOUND) && !meta.issn.is_empty() {
        rec.issn = meta.issn;
    }
    if (rec.eissn.is_empty() || rec.eissn == INFO_NOT_FOUND) && !meta.eissn.is_empty() {
        rec.eissn = meta.eissn;
    }
    if !meta.subjects.is_empty() && (rec.subject_area.is_empty() || rec.subject_area == "Umum") {
        rec.subject_area = meta.subjects.join(", ");
    }
    if !meta.issue_dates.is_empty() {
        update_max_year(rec, &meta.issue_dates);
    }
    if rec.template_url.is_none() {
        rec.template_url = heuristics::extract_template_url(html, page_url);
    }
    if rec.turnaround_weeks.is_none() {
        if let Some((w, days, lbl)) = heuristics::extract_turnaround_details(&plain) {
            rec.turnaround_weeks = Some(w);
            rec.turnaround_days = Some(days);
            rec.turnaround_label = lbl;
        }
    }
    if rec.citation_style.is_none() {
        rec.citation_style = heuristics::extract_citation_style(&plain);
    }
    if rec.word_limit.is_none() {
        rec.word_limit = heuristics::extract_word_limit(&plain);
    }
    if rec.max_similarity_pct.is_none() {
        rec.max_similarity_pct = heuristics::extract_max_similarity_pct(&plain);
    }
    for idx_name in heuristics::extract_extra_indexes(html) {
        if !rec
            .extra_indexes
            .iter()
            .any(|x| x.eq_ignore_ascii_case(&idx_name))
        {
            rec.extra_indexes.push(idx_name);
        }
    }
    if let Some(open_flag) = heuristics::extract_submission_open(&plain) {
        if rec.submission_open.is_none() || !open_flag {
            rec.submission_open = Some(open_flag);
        }
    }

    if rec.focus_and_scope.trim().is_empty()
        || rec.focus_and_scope == INFO_NOT_FOUND
        || focus::is_boilerplate_noise(&rec.focus_and_scope)
    {
        let extracted = focus::extract_focus_and_scope_from_html(html, is_homepage);
        if extracted != INFO_NOT_FOUND {
            rec.focus_and_scope = extracted;
            if page_url.to_ascii_lowercase().contains("about") && rec.about_url.is_empty() {
                rec.about_url = page_url.to_string();
            }
        } else if focus::is_boilerplate_noise(&rec.focus_and_scope) {
            rec.focus_and_scope = INFO_NOT_FOUND.to_string();
        }
    }

    // Extract contacts
    let (new_em, new_ph) = contact::extract_contacts(html, &plain, &rec.website_url);
    if !new_em.is_empty() {
        let mut combined: Vec<String> = rec
            .email
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        for e in new_em.split(',').map(str::trim) {
            if !e.is_empty() && !combined.iter().any(|x| x.eq_ignore_ascii_case(e)) {
                combined.push(e.to_string());
            }
        }
        combined.truncate(3);
        rec.email = combined.join(", ");
        if rec.contact_url.is_empty() && page_url.to_ascii_lowercase().contains("contact") {
            rec.contact_url = page_url.to_string();
        }
    }
    if !new_ph.is_empty() {
        let mut combined: Vec<String> = rec
            .phone
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        for p in new_ph.split(',').map(str::trim) {
            if !p.is_empty() && !combined.contains(&p.to_string()) {
                combined.push(p.to_string());
            }
        }
        combined.truncate(3);
        rec.phone = combined.join(", ");
    }

    // Always scan fee/editorial pages until a concrete Paid APC is confirmed (Paid Always Beats Free)
    if rec.apc_category() != "paid" {
        let (parsed_apc, sub_fee, evidence) = apc::extract_apc_contextual_html_with_evidence(html);
        apply_submission_fee(rec, sub_fee);
        apply_apc_with_paid_priority(rec, parsed_apc, evidence);
    } else {
        // The submission fee is often on a later page than the APC, and the total needs both.
        apply_submission_fee(rec, apc::parse_submission_fee(&plain));
    }

    let url_low = page_url.to_ascii_lowercase();
    if rec.apc_raw_text.len() < 2800
        && (url_low.contains("submission")
            || url_low.contains("fee")
            || url_low.contains("apc")
            || url_low.contains("biaya")
            || url_low.contains("editorial")
            || url_low.contains("policy")
            || url_low.contains("custom")
            || is_homepage)
    {
        rec.apc_raw_text.push('\n');
        rec.apc_raw_text
            .push_str(&plain.chars().take(1500).collect::<String>());
    }

    // Grab current issue recency hints on homepage; announcements feed only schedule hints, not issue year.
    if is_homepage {
        const SEL_ISSUE_YEAR: &str = ".current_issue, #currentIssue, .obj_issue_toc, .issue-summary, .current_issue_title, .obj_article_summary .published";
        const SEL_ANNOUNCE_HINT: &str =
            ".cmp_announcements, .obj_announcement_summary, #announcementsHome";
        let doc = Html::parse_document(html);
        let mut year_texts = Vec::new();
        if let Ok(sel) = Selector::parse(SEL_ISSUE_YEAR) {
            for el in doc.select(&sel) {
                let t = el.text().collect::<Vec<_>>().join(" ").trim().to_string();
                if !t.is_empty() {
                    archive_hints.push(t.clone());
                    year_texts.push(t);
                }
            }
        }
        if let Ok(sel) = Selector::parse(SEL_ANNOUNCE_HINT) {
            for el in doc.select(&sel) {
                let t = el.text().collect::<Vec<_>>().join(" ").trim().to_string();
                if !t.is_empty() {
                    archive_hints.push(t);
                }
            }
        }
        update_max_year(rec, &year_texts);
    }
}

pub async fn deep_enrich_record(
    client: &reqwest::Client,
    breaker: Arc<DomainBreaker>,
    cache: SharedCache,
    rec: JournalRecord,
    cancel_flag: Arc<AtomicBool>,
) -> JournalRecord {
    let crawl = deep_enrich_record_inner(client, breaker, cache, rec.clone(), cancel_flag, false);
    keep_on_panic(rec, crawl).await
}

/// Await `crawl`; if it panics, return `original` flagged for a manual check. One broken page must
/// not make its journal vanish from the results.
async fn keep_on_panic(
    original: JournalRecord,
    crawl: impl std::future::Future<Output = JournalRecord>,
) -> JournalRecord {
    let mut crawl = std::pin::pin!(crawl);
    let outcome =
        std::future::poll_fn(
            |cx| match crate::error::catch_handled(|| crawl.as_mut().poll(cx)) {
                Some(poll) => poll.map(Some),
                None => std::task::Poll::Ready(None),
            },
        )
        .await;
    outcome.unwrap_or_else(|| {
        let mut rec = original;
        // A fee already known from the portal stays.
        if rec.apc_status.is_empty() || rec.apc_status == APC_UNKNOWN {
            rec.apc_status = CHECK_FAILED_LABEL.to_string();
        }
        rec.server_status = CHECK_FAILED_LABEL.to_string();
        append_source_note(
            &mut rec,
            "Perlu Cek Manual: halaman jurnal ini gagal diproses otomatis",
        );
        rec.issn_valid = heuristics::has_valid_issn_pair(&rec.issn, &rec.eissn);
        rec.is_incomplete = true;
        rec
    })
}

/// Turns the quick-check input into an `http(s)` address, or explains why it is not one.
/// A bare domain such as `jurnal.univ.ac.id/index.php/x` gets `https://`.
pub fn normalize_journal_url(raw: &str) -> Result<(String, Url), String> {
    const INVALID: &str = "URL tidak valid. Contoh: https://jurnal.kampus.ac.id/index.php/nama";
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Masukkan URL website jurnal OJS terlebih dahulu.".to_string());
    }
    if trimmed.chars().any(char::is_whitespace) {
        return Err(INVALID.to_string());
    }
    let normalized = match trimmed.split_once("://") {
        Some((scheme, rest))
            if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") =>
        {
            format!("{}://{rest}", scheme.to_ascii_lowercase())
        }
        Some(_) => return Err("URL harus diawali http:// atau https://".to_string()),
        None => format!("https://{trimmed}"),
    };
    let parsed = Url::parse(&normalized).map_err(|_| INVALID.to_string())?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(INVALID.to_string());
    }
    let host_ok = match parsed.host() {
        Some(url::Host::Domain(domain)) => {
            let labels: Vec<&str> = domain.trim_end_matches('.').split('.').collect();
            labels.len() >= 2
                && labels.iter().all(|label| {
                    !label.is_empty()
                        && label
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                })
                && labels.last().is_some_and(|tld| {
                    tld.len() >= 2 && tld.chars().any(|c| c.is_ascii_alphabetic())
                })
        }
        // The parser also reads "123" or "1.5" as IPv4, so require the dotted form as typed.
        Some(url::Host::Ipv4(ip)) => normalized.contains(&ip.to_string()),
        Some(url::Host::Ipv6(_)) => true,
        None => false,
    };
    if !host_ok {
        return Err(INVALID.to_string());
    }
    Ok((normalized, parsed))
}

/// Analyze a single user-supplied OJS URL deeply (including `/about/editorialTeam` probe).
pub async fn analyze_single_ojs_url(
    client: &reqwest::Client,
    breaker: Arc<DomainBreaker>,
    cache: SharedCache,
    raw_url: &str,
) -> Result<JournalRecord, String> {
    let (normalized_input, parsed) = normalize_journal_url(raw_url)?;
    net_guard::check_url(&parsed).map_err(|blocked| blocked.to_string())?;
    let host_fallback = parsed.host_str().unwrap_or("Jurnal OJS").to_string();

    let seed = JournalRecord {
        title: String::new(),
        website_url: normalized_input,
        source_portal: "Cek URL OJS".to_string(),
        ..Default::default()
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let crawl = deep_enrich_record_inner(client, breaker, cache, seed.clone(), cancel, true);
    let mut enriched = keep_on_panic(seed, crawl).await;
    if enriched.title.trim().is_empty() {
        enriched.title = host_fallback;
    }
    Ok(enriched)
}

/// Fetches the pages of one journal and remembers what the safety limits kept out, so the result
/// can say so instead of looking complete.
struct SiteFetcher<'a> {
    client: &'a reqwest::Client,
    breaker: &'a DomainBreaker,
    per_req: Duration,
    deadline: tokio::time::Instant,
    page_cut: AtomicBool,
    pdf_cut: AtomicBool,
    address_blocked: AtomicBool,
}

impl SiteFetcher<'_> {
    async fn get(
        &self,
        url: &str,
        if_none_match: Option<&str>,
        if_modified_since: Option<&str>,
    ) -> Result<FetchOutcome, String> {
        let res = safe_fetch_html_with_budget(
            self.client,
            self.breaker,
            url,
            self.per_req,
            if_none_match,
            if_modified_since,
            Some(self.deadline),
        )
        .await;
        match &res {
            Ok(page) if page.truncated => self.page_cut.store(true, Ordering::Relaxed),
            Ok(_) => {}
            Err(err) => self.note_error(err),
        }
        res
    }

    fn note_error(&self, err: &str) {
        let flag = if err == BLOCKED_ADDRESS {
            &self.address_blocked
        } else if err.starts_with("content_too_large") {
            &self.page_cut
        } else if err.starts_with("pdf_too_large") {
            &self.pdf_cut
        } else {
            return;
        };
        flag.store(true, Ordering::Relaxed);
    }
}

async fn deep_enrich_record_inner(
    client: &reqwest::Client,
    breaker: Arc<DomainBreaker>,
    cache: SharedCache,
    mut rec: JournalRecord,
    cancel_flag: Arc<AtomicBool>,
    probe_editorial: bool,
) -> JournalRecord {
    rec.cache_version = CACHE_VERSION.to_string();
    rec.publisher = sanitize_publisher_name(&rec.publisher);

    if !rec.website_url.starts_with("http") || rec.website_url.contains("kemdiktisaintek.go.id") {
        if rec.apc_status.is_empty() {
            rec.apc_status = APC_UNKNOWN.to_string();
        }
        if rec.focus_and_scope.trim().is_empty()
            || rec.focus_and_scope == INFO_NOT_FOUND
            || focus::is_boilerplate_noise(&rec.focus_and_scope)
        {
            rec.focus_and_scope = focus::synthesize_focus_scope(&rec.title, &rec.subject_area);
        }
        rec.issn_valid = heuristics::has_valid_issn_pair(&rec.issn, &rec.eissn);
        rec.refresh_activity_status(false, month::current_local_year());
        return rec;
    }

    // Step 0: Check SQLite WAL cache (incomplete records automatically bypassed inside `cache.get`)
    let found = rec.clone();
    let hit = with_cache(&cache, move |db| {
        db.get_with_portal_update(&found.website_url, &found)
    });
    if let Some(Ok(Some(cached))) = hit.await {
        return cached;
    }

    // A fee from DOAJ or OpenAlex is only a fallback, so the website is read as if none were known.
    let directory = rec.fee_is_from_directory().then(|| rec.clone());
    if directory.is_some() {
        rec.set_fee_from(&JournalRecord::default());
    }

    let base_root = normalize_journal_home_url(&rec.website_url);
    let mut broken_archive = false;
    let used_insecure_tls = Arc::new(AtomicBool::new(false));
    let used_insecure_tls_inner = Arc::clone(&used_insecure_tls);
    let hard_deadline = tokio::time::Instant::now() + Duration::from_millis(OJS_HARD_TIMEOUT_MS);
    let per_req = Duration::from_millis(OJS_PER_REQ_TIMEOUT_MS);
    let site = SiteFetcher {
        client,
        breaker: &breaker,
        per_req,
        deadline: hard_deadline,
        page_cut: AtomicBool::new(false),
        pdf_cut: AtomicBool::new(false),
        address_blocked: AtomicBool::new(false),
    };
    let crawl_fut = async {
        let mut agg_text = String::new();
        let mut archive_hints = Vec::new();

        let url = rec.website_url.clone();
        let (if_none_match, if_modified_since) =
            with_cache(&cache, move |db| db.get_conditional_headers(&url).ok())
                .await
                .flatten()
                .flatten()
                .unwrap_or_default();

        let mut home_res = site
            .get(
                &rec.website_url,
                if_none_match.as_deref(),
                if_modified_since.as_deref(),
            )
            .await;

        // Fallback to normalized OJS root URL if portal pointed to a 404 sub-path (e.g. /PublicationFees)
        if let Ok(ref resp) = home_res {
            if resp.status == 404 && base_root != rec.website_url && base_root.starts_with("http") {
                rec.website_url = base_root.clone();
                home_res = site.get(&base_root, None, None).await;
            }
        }
        // OJS builds its homepage slowly on busy servers while the other pages answer at once. They
        // carry the same menu, so the fee and contact pages can still be found.
        let mut home_skipped = false;
        if home_res.as_ref().is_err_and(|e| e == "timeout") && !cancel_flag.load(Ordering::Relaxed)
        {
            let entry = site
                .get(&format!("{base_root}/about/submissions"), None, None)
                .await;
            if entry
                .as_ref()
                .is_ok_and(|p| p.status == 200 && !p.cloudflare_blocked)
            {
                home_skipped = true;
                home_res = entry;
                append_source_note(
                    &mut rec,
                    "Beranda situs terlalu lambat, data dibaca dari subhalaman",
                );
            }
        }
        match home_res {
            Err(err) => {
                if err.contains("timeout") {
                    rec.apc_status = TIMEOUT_APC_LABEL.to_string();
                    rec.server_status = "Timeout / Cek Manual".to_string();
                } else if err == "domain_refused_cached" {
                    // The host refused us; the journal itself may well be alive.
                    rec.apc_status = RATE_LIMITED_LABEL.to_string();
                    rec.server_status = "Dibatasi Situs / Cek Manual".to_string();
                } else if err == BLOCKED_ADDRESS {
                    rec.apc_status = CHECK_FAILED_LABEL.to_string();
                    rec.server_status = "Alamat Lokal Diblokir / Cek Manual".to_string();
                } else if err.starts_with("content_too_large") {
                    rec.apc_status = CHECK_FAILED_LABEL.to_string();
                    rec.server_status = "Halaman Terlalu Besar / Cek Manual".to_string();
                } else {
                    rec.apc_status = DEAD_LINK_TEXT.to_string();
                    rec.server_status = "Non-Aktif".to_string();
                }
                rec.is_incomplete = true;
            }
            Ok(mut home) => {
                if home.insecure_tls {
                    used_insecure_tls_inner.store(true, Ordering::Relaxed);
                }
                if home.status == 304 {
                    let url = rec.website_url.clone();
                    let fresh = with_cache(&cache, move |db| {
                        let _ = db.touch_entry(&url);
                        db.get(&url)
                    });
                    if let Some(Ok(Some(cached))) = fresh.await {
                        rec = cached;
                        return;
                    }
                }
                if home.cloudflare_blocked || home.status == 403 || home.status == 503 {
                    #[cfg(feature = "plus")]
                    {
                        if let Ok(rendered) =
                            crate::plus::browser_sidecar::fetch_dom_headless(&rec.website_url, 12)
                                .await
                        {
                            if !rendered_dom_is_challenge(&rendered.html) {
                                if rendered.truncated {
                                    site.page_cut.store(true, Ordering::Relaxed);
                                }
                                home.html = rendered.html;
                                home.status = 200;
                                home.cloudflare_blocked = false;
                                rec.bot_protected = false;
                                append_source_note(&mut rec, "Rendered via JSFS+ Headless");
                            }
                        }
                    }
                }
                #[cfg(feature = "plus")]
                if home.status == 200
                    && !home.cloudflare_blocked
                    && crate::plus::browser_sidecar::is_empty_js_spa_shell(&home.html)
                {
                    if let Ok(rendered) =
                        crate::plus::browser_sidecar::fetch_dom_headless(&rec.website_url, 12).await
                    {
                        if rendered_dom_is_challenge(&rendered.html) {
                            home.cloudflare_blocked = true;
                            rec.bot_protected = true;
                        } else {
                            if rendered.truncated {
                                site.page_cut.store(true, Ordering::Relaxed);
                            }
                            home.html = rendered.html;
                            if !rec.data_source_note.contains("Headless") {
                                append_source_note(&mut rec, "Rendered via JSFS+ Headless (SPA)");
                            }
                        }
                    }
                }
                if home.cloudflare_blocked || home.status == 403 || home.status == 503 {
                    rec.bot_protected = true;
                    rec.apc_status = "Proteksi Bot (Buka Web)".to_string();
                    rec.server_status = "Proteksi Bot / Cloudflare".to_string();
                    rec.activity_status = "Proteksi Bot (Buka Web)".to_string();
                    rec.is_dormant = false;

                    let target_issn = if heuristics::is_valid_issn_checksum(&rec.issn) {
                        rec.issn.clone()
                    } else if heuristics::is_valid_issn_checksum(&rec.eissn) {
                        rec.eissn.clone()
                    } else {
                        String::new()
                    };

                    if !target_issn.is_empty() {
                        if let Some(tri) = crate::scraper::international::triangulate_issn_metadata(
                            client,
                            &target_issn,
                            crate::config::USD_TO_IDR_RATE,
                        )
                        .await
                        {
                            if !rec.title.is_empty() && !tri.title.is_empty() {
                                let sim =
                                    heuristics::jaccard_token_similarity(&rec.title, &tri.title);
                                let is_abbrev =
                                    heuristics::is_acronym_match(&rec.title, &tri.title);
                                if sim < 0.35 && !is_abbrev {
                                    rec.issn_name_mismatch = true;
                                    rec.issn_registered_name = tri.title.clone();
                                }
                            }
                            if rec.title.is_empty() {
                                rec.title = tri.title.clone();
                            }
                            if rec.publisher.is_empty() {
                                rec.publisher = tri.publisher.clone();
                            }
                            if rec.last_issue_year.is_none() {
                                rec.last_issue_year = tri.last_issue_year;
                                rec.refresh_activity_status(false, month::current_local_year());
                            }
                            if rec.apc_category() == "unknown" && tri.apc_category() != "unknown" {
                                rec.apc_status = tri.apc_status.clone();
                                rec.publication_fee = tri.publication_fee.clone();
                                rec.apc_idr_numeric = tri.apc_idr_numeric;
                                rec.publication_fee_idr = tri.publication_fee_idr;
                                rec.apc_evidence = tri.apc_evidence.clone();
                                rec.apc_confidence = crate::models::ApcConfidence::High;
                            }
                            if rec.focus_and_scope.trim().is_empty()
                                || rec.focus_and_scope == INFO_NOT_FOUND
                            {
                                rec.focus_and_scope = tri.focus_and_scope.clone();
                            }
                            rec.data_source_note = "Data diverifikasi via ISSN (DOAJ/OpenAlex/Crossref) karena web OJS memakai proteksi bot".to_string();
                        }
                    }

                    rec.is_incomplete = true;
                    return;
                }
                if let Some(lbl) = apc_label_for_fetch(home.status, home.rate_limited) {
                    rec.apc_status = lbl.to_string();
                    if home.rate_limited {
                        rec.server_status = "Dibatasi Situs (HTTP 429)".to_string();
                    }
                    rec.is_incomplete = true;
                    return;
                }
                if home.final_url.starts_with("http") && !home.final_url.contains("kemdiktisaintek")
                {
                    rec.website_url = normalize_journal_home_url(&home.final_url);
                } else {
                    rec.website_url = normalize_journal_home_url(&rec.website_url);
                }
                let plain_home = focus::sanitize_html_text(&home.html);
                if let Some(redir_url) =
                    heuristics::extract_html_redirect_url(&home.html, &plain_home, &rec.website_url)
                {
                    rec.website_url = normalize_journal_home_url(&redir_url);
                    if let Ok(redir_out) = site.get(&redir_url, None, None).await {
                        if redir_out.insecure_tls {
                            used_insecure_tls_inner.store(true, Ordering::Relaxed);
                        }
                        if redir_out.cloudflare_blocked
                            || redir_out.status == 403
                            || redir_out.status == 503
                        {
                            rec.bot_protected = true;
                            rec.apc_status = "Proteksi Bot (Buka Web)".to_string();
                            rec.server_status = "Proteksi Bot / Cloudflare".to_string();
                            rec.activity_status = "Proteksi Bot (Buka Web)".to_string();
                            rec.is_dormant = false;
                            rec.is_incomplete = true;
                            return;
                        }
                        if redir_out.status < 400 {
                            if redir_out.final_url.starts_with("http")
                                && !redir_out.final_url.contains("kemdiktisaintek")
                            {
                                rec.website_url = normalize_journal_home_url(&redir_out.final_url);
                            }
                            home = redir_out;
                        }
                    }
                }
                let effective_base = normalize_journal_home_url(&rec.website_url);
                rec.website_url = effective_base.clone();
                absorb_page(
                    &mut rec,
                    &home.final_url,
                    &home.html,
                    !home_skipped,
                    &mut agg_text,
                    &mut archive_hints,
                    &mut broken_archive,
                );
                let (m_nums_home, m_names_home, sched_home) =
                    month::resolve_schedule_and_frequency(&agg_text);
                if !m_nums_home.is_empty() {
                    rec.publish_month_nums = m_nums_home;
                    rec.publish_months = m_names_home;
                    rec.publish_schedule = sched_home;
                    rec.next_issue_estimate =
                        month::get_next_issue_estimate_now(&rec.publish_month_nums);
                }

                if (!has_complete_core_data(&rec) || rec.last_issue_year.is_none())
                    && !cancel_flag.load(Ordering::Relaxed)
                {
                    let (fee_links, contact_links, scope_links, archive_links) =
                        discover_ojs_links(&home.html, &effective_base);

                    let mut candidates: Vec<String> = Vec::new();
                    let mut more_fee_pages: Vec<String> =
                        fee_links.iter().skip(2).cloned().collect();
                    candidates.extend(fee_links.into_iter().take(2));
                    candidates.push(format!("{effective_base}/about/submissions"));
                    candidates.push(format!("{effective_base}/about/editorialPolicies"));
                    candidates.push(format!("{effective_base}/announcement"));
                    candidates.extend(contact_links.into_iter().take(2));
                    candidates.extend(scope_links.into_iter().take(2));
                    candidates.push(format!("{effective_base}/about/contact"));
                    candidates.push(format!("{effective_base}/about"));
                    candidates.push(format!("{effective_base}/about/editorialTeam"));

                    let mut visited = HashSet::new();
                    visited.insert(rec.website_url.clone());
                    if home_skipped {
                        visited.insert(format!("{effective_base}/about/submissions"));
                    }

                    let mut pdf_fee_links = discover_ojs_pdf_fee_links(&home.html, &effective_base);
                    let fetch_page = |url: String| {
                        let site = &site;
                        async move { site.get(&url, None, None).await }
                    };
                    let max_visits = if probe_editorial { 7 } else { 5 };
                    let batch: Vec<String> = candidates
                        .into_iter()
                        .filter(|sub| visited.insert(sub.clone()))
                        .take(max_visits)
                        .collect();
                    if !batch.is_empty() && !cancel_flag.load(Ordering::Relaxed) {
                        let sub_results = futures_util::future::join_all(
                            batch.iter().map(|sub| site.get(sub, None, None)),
                        )
                        .await;
                        for (sub, res) in batch.into_iter().zip(sub_results) {
                            if let Ok(sub_out) = res {
                                if sub_out.insecure_tls {
                                    used_insecure_tls_inner.store(true, Ordering::Relaxed);
                                }
                                if sub_out.status == 200 && !sub_out.cloudflare_blocked {
                                    if rec.apc_category() == "unknown" {
                                        more_fee_pages.extend(
                                            discover_ojs_links(&sub_out.html, &effective_base).0,
                                        );
                                    }
                                    if pdf_fee_links.len() < 2 {
                                        for p_url in discover_ojs_pdf_fee_links(
                                            &sub_out.html,
                                            &effective_base,
                                        ) {
                                            if !pdf_fee_links.contains(&p_url) {
                                                pdf_fee_links.push(p_url);
                                                if pdf_fee_links.len() >= 2 {
                                                    break;
                                                }
                                            }
                                        }
                                    }
                                    absorb_page(
                                        &mut rec,
                                        &sub,
                                        &sub_out.html,
                                        false,
                                        &mut agg_text,
                                        &mut archive_hints,
                                        &mut broken_archive,
                                    );
                                }
                            }
                        }
                    }

                    if probe_editorial
                        && rec.editor_in_chief.is_none()
                        && !cancel_flag.load(Ordering::Relaxed)
                    {
                        let ed_urls: Vec<String> = ["/about/editorialTeam", "/about/contact"]
                            .iter()
                            .map(|path| format!("{effective_base}{path}"))
                            .filter(|url| visited.insert(url.clone()))
                            .collect();
                        let mut ed_pages: FuturesOrdered<_> =
                            ed_urls.iter().cloned().map(fetch_page).collect();
                        for ed_url in ed_urls {
                            if let Some(Ok(ed_out)) = ed_pages.next().await {
                                if ed_out.insecure_tls {
                                    used_insecure_tls_inner.store(true, Ordering::Relaxed);
                                }
                                if ed_out.status == 200 && !ed_out.cloudflare_blocked {
                                    absorb_page(
                                        &mut rec,
                                        &ed_url,
                                        &ed_out.html,
                                        false,
                                        &mut agg_text,
                                        &mut archive_hints,
                                        &mut broken_archive,
                                    );
                                    if rec.editor_in_chief.is_some() {
                                        break;
                                    }
                                }
                            }
                        }
                    }

                    // Global aggregated pass across homepage + subpages (Paid Always Beats Free)
                    if rec.apc_category() != "paid" && !agg_text.trim().is_empty() {
                        let (parsed_agg, ev_agg) = apc::parse_apc_with_evidence(&agg_text);
                        apply_apc_with_paid_priority(&mut rec, parsed_agg, ev_agg);
                    }

                    // Extract APC from linked OJS Author Fees / SK PDF documents (< 3 MB) when HTML lacks paid APC
                    // Without a year the archive is read in any case, so it need not wait for the PDFs.
                    // Its content is still applied after theirs.
                    let arc_url = archive_links
                        .first()
                        .cloned()
                        .unwrap_or_else(|| format!("{effective_base}/issue/archive"));
                    let cancelled = cancel_flag.load(Ordering::Relaxed);
                    let read_pdfs = rec.apc_category() != "paid" && !cancelled;
                    let read_archive = rec.last_issue_year.is_none() && !cancelled;
                    // Still no fee: read the fee pages that did not fit into the first batch.
                    more_fee_pages.push(format!("{effective_base}/about/journalSponsorship"));
                    let fee_pages: Vec<String> = more_fee_pages
                        .into_iter()
                        .filter(|url| visited.insert(url.clone()))
                        .take(if rec.apc_category() == "unknown" && !cancelled {
                            3
                        } else {
                            0
                        })
                        .collect();
                    let (fee_results, pdf_results, early_archive) = tokio::join!(
                        futures_util::future::join_all(fee_pages.iter().cloned().map(fetch_page)),
                        futures_util::future::join_all(
                            pdf_fee_links
                                .iter()
                                .take(if read_pdfs { 2 } else { 0 })
                                .map(|u| safe_fetch_pdf_bytes(client, &breaker, u, per_req)),
                        ),
                        async {
                            if read_archive {
                                Some(fetch_page(arc_url.clone()).await)
                            } else {
                                None
                            }
                        }
                    );
                    for (url, res) in fee_pages.iter().zip(fee_results) {
                        let Ok(page) = res else { continue };
                        if page.insecure_tls {
                            used_insecure_tls_inner.store(true, Ordering::Relaxed);
                        }
                        if page.status == 200 && !page.cloudflare_blocked {
                            absorb_page(
                                &mut rec,
                                url,
                                &page.html,
                                false,
                                &mut agg_text,
                                &mut archive_hints,
                                &mut broken_archive,
                            );
                        }
                    }
                    for result in pdf_results {
                        let (bytes, tls_fb) = match result {
                            Ok(pdf) => pdf,
                            Err(err) => {
                                site.note_error(&err);
                                continue;
                            }
                        };
                        if tls_fb {
                            used_insecure_tls_inner.store(true, Ordering::Relaxed);
                        }
                        let extracted = tokio::task::spawn_blocking(move || {
                            crate::error::catch_handled(|| {
                                let raw_txt =
                                    match crate::parser::doc_matcher::extract_text_from_pdf_bytes(
                                        &bytes,
                                    ) {
                                        // A refused file must not be opened by OCR either.
                                        Err(e @ crate::error::JsfsError::UnsafeDocument(_)) => {
                                            return Err(e);
                                        }
                                        other => other.unwrap_or_default(),
                                    };
                                #[cfg(feature = "plus")]
                                {
                                    let ocr = crate::plus::ocr::recover_pdf_text_with_ocr_fallback(
                                        &bytes, &raw_txt,
                                    );
                                    Ok::<(String, bool), crate::error::JsfsError>((
                                        ocr.text,
                                        ocr.recovered_via_ocr,
                                    ))
                                }
                                #[cfg(not(feature = "plus"))]
                                Ok::<(String, bool), crate::error::JsfsError>((raw_txt, false))
                            })
                        })
                        .await;
                        if let Ok(Some(Err(crate::error::JsfsError::UnsafeDocument(why)))) =
                            &extracted
                        {
                            tracing::warn!("fee PDF refused: {why}");
                            site.pdf_cut.store(true, Ordering::Relaxed);
                        }
                        if let Ok(Some(Ok((pdf_txt, via_ocr)))) = extracted {
                            if via_ocr && !rec.data_source_note.contains("OCR") {
                                append_source_note(&mut rec, "Biaya PDF dipulihkan via OCR");
                            }
                            let snippet_pdf: String = pdf_txt.chars().take(45_000).collect();
                            if !snippet_pdf.trim().is_empty() {
                                let (parsed_raw, ev_pdf) =
                                    apc::parse_apc_with_evidence(&snippet_pdf);
                                if via_ocr && matches!(parsed_raw, apc::ApcParsed::Free) {
                                    append_source_note(
                                        &mut rec,
                                        "APC gratis terdeteksi dari OCR, perlu cek manual",
                                    );
                                }
                                let parsed_pdf = accept_ocr_apc(parsed_raw, via_ocr);
                                apply_apc_with_paid_priority(&mut rec, parsed_pdf, ev_pdf);
                                apply_submission_fee(
                                    &mut rec,
                                    apc::parse_submission_fee(&snippet_pdf),
                                );
                                agg_text.push('\n');
                                agg_text.push_str(&snippet_pdf);
                                if rec.apc_category() == "paid" {
                                    break;
                                }
                            }
                        }
                    }
                    if rec.turnaround_weeks.is_none() && !agg_text.trim().is_empty() {
                        if let Some((w, days, lbl)) =
                            heuristics::extract_turnaround_details(&agg_text)
                        {
                            rec.turnaround_weeks = Some(w);
                            rec.turnaround_days = Some(days);
                            rec.turnaround_label = lbl;
                        }
                    }
                    if rec.article_languages.is_empty() {
                        rec.article_languages = heuristics::detect_article_languages(
                            &rec.title,
                            &rec.focus_and_scope,
                            &agg_text,
                            rec.is_international,
                        );
                    }
                    if rec.risk_warning.is_none() {
                        rec.risk_warning =
                            heuristics::evaluate_journal_risk(&rec, &agg_text, None, None);
                    }

                    // Resolve publish months & latest issue year from archive when still missing
                    let (mut m_nums, mut m_names, mut sched_str) =
                        month::resolve_schedule_and_frequency(&agg_text);

                    if (m_nums.is_empty() || rec.last_issue_year.is_none())
                        && !cancel_flag.load(Ordering::Relaxed)
                    {
                        // The homepage shows only the current issue, so the archive is read as well.
                        let mut issue_titles = Vec::new();
                        let arc_res = match early_archive {
                            Some(res) => res,
                            None => fetch_page(arc_url).await,
                        };
                        if let Ok(arc_out) = arc_res {
                            if arc_out.insecure_tls {
                                used_insecure_tls_inner.store(true, Ordering::Relaxed);
                            }
                            if arc_out.status == 200 {
                                if arc_out
                                    .html
                                    .to_ascii_lowercase()
                                    .contains("navigation.archives")
                                {
                                    broken_archive = true;
                                }
                                let doc = Html::parse_document(&arc_out.html);
                                if let Ok(sel) = Selector::parse(
                                        ".obj_issue_summary .title, .obj_issue_summary .published, .obj_issue_summary h2, .obj_issue_summary h3, a.title, .obj_issue_toc h2, .obj_issue_toc h3, h2, h3, h4",
                                    ) {
                                        let titles: Vec<String> = doc
                                            .select(&sel)
                                            .map(|e| e.text().collect::<Vec<_>>().join(" ").trim().to_string())
                                            .filter(|t| {
                                                let l = t.to_ascii_lowercase();
                                                l.contains("vol") || l.contains("no") || l.contains("issue") || l.contains("202") || l.contains("201")
                                            })
                                            .take(20)
                                            .collect();
                                        update_max_year(&mut rec, &titles);
                                        if titles.is_empty() && rec.last_issue_year.is_none() {
                                            broken_archive = true;
                                        }
                                        issue_titles = titles;
                                    }
                            }
                        }
                        if m_nums.is_empty() {
                            issue_titles.append(&mut archive_hints);
                            m_nums = month::extract_months_from_archive_titles(&issue_titles);
                            m_names = month::month_nums_to_names_id(&m_nums);
                            sched_str =
                                month::schedule_label(&m_nums, month::stated_frequency(&agg_text));
                        }
                    }

                    // Fallback to XML OAI-PMH & Atom/RSS feeds if the HTML archive didn't yield a year.
                    // All are requested together but read in this order, so the first source with a
                    // year wins however fast the others answer; the rest are then dropped.
                    if rec.last_issue_year.is_none() && !cancel_flag.load(Ordering::Relaxed) {
                        const YEAR_SOURCES: [(&str, YearReader, &str); 4] = [
                            (
                                "/oai?verb=ListIdentifiers&metadataPrefix=oai_dc",
                                extract_year_from_oai_xml,
                                "Tahun terbit diperkirakan dari OAI-PMH",
                            ),
                            (
                                "/gateway/plugin/WebFeedGatewayPlugin/atom",
                                extract_year_from_feed_xml,
                                "Tahun terbit diperkirakan dari feed",
                            ),
                            (
                                "/feed/atom",
                                extract_year_from_feed_xml,
                                "Tahun terbit diperkirakan dari feed",
                            ),
                            (
                                "/feed",
                                extract_year_from_feed_xml,
                                "Tahun terbit diperkirakan dari feed",
                            ),
                        ];
                        let mut pages: FuturesOrdered<_> = YEAR_SOURCES
                            .iter()
                            .map(|(path, _, _)| fetch_page(format!("{effective_base}{path}")))
                            .collect();
                        for (_, read_year, note) in YEAR_SOURCES {
                            let Some(Ok(page)) = pages.next().await else {
                                continue;
                            };
                            if page.status != 200 || page.cloudflare_blocked {
                                continue;
                            }
                            if let Some(y) = read_year(&page.html) {
                                rec.last_issue_year = Some(y);
                                append_source_note(&mut rec, note);
                                broken_archive = false;
                                break;
                            }
                        }
                    }

                    rec.publish_month_nums = m_nums;
                    rec.publish_months = m_names;
                    if !sched_str.is_empty() {
                        rec.publish_schedule = sched_str;
                    }
                    rec.next_issue_estimate =
                        month::get_next_issue_estimate_now(&rec.publish_month_nums);
                } else {
                    let (m_nums, m_names, sched_str) =
                        month::resolve_schedule_and_frequency(&agg_text);
                    if !m_nums.is_empty() {
                        rec.publish_month_nums = m_nums;
                        rec.publish_months = m_names;
                        rec.publish_schedule = sched_str;
                        rec.next_issue_estimate =
                            month::get_next_issue_estimate_now(&rec.publish_month_nums);
                    }
                }
                if home_skipped && !has_complete_core_data(&rec) {
                    rec.is_incomplete = true;
                    if rec.apc_category() == "unknown" {
                        rec.apc_status = TIMEOUT_APC_LABEL.to_string();
                        rec.server_status = "Timeout / Cek Manual".to_string();
                    }
                }
            }
        }
    };

    if tokio::time::timeout(Duration::from_millis(OJS_HARD_TIMEOUT_MS), crawl_fut)
        .await
        .is_err()
    {
        if rec.apc_status.is_empty() || rec.apc_status == APC_UNKNOWN {
            rec.apc_status = TIMEOUT_APC_LABEL.to_string();
        }
        rec.server_status = format!("Timeout (Batas {} dtk)", OJS_HARD_TIMEOUT_MS / 1000);
        rec.is_incomplete = true;
    }

    if let Some(directory) = directory {
        if rec.apc_category() == "unknown" {
            rec.set_fee_from(&directory);
        }
    }
    if rec.apc_status.is_empty() {
        rec.apc_status = APC_UNKNOWN.to_string();
    }
    rec.publisher = sanitize_publisher_name(&rec.publisher);
    if rec.focus_and_scope.trim().is_empty()
        || rec.focus_and_scope == INFO_NOT_FOUND
        || focus::is_boilerplate_noise(&rec.focus_and_scope)
    {
        rec.focus_and_scope = focus::synthesize_focus_scope(&rec.title, &rec.subject_area);
    }
    if rec.article_languages.is_empty() {
        rec.article_languages = heuristics::detect_article_languages(
            &rec.title,
            &rec.focus_and_scope,
            "",
            rec.is_international,
        );
    }
    if rec.risk_warning.is_none() {
        rec.risk_warning = heuristics::evaluate_journal_risk(&rec, "", None, None);
    }
    if used_insecure_tls.load(Ordering::Relaxed) {
        rec.insecure_tls = true;
        let tls_note = "TLS tidak terverifikasi: sertifikat situs jurnal bermasalah, data diambil tanpa verifikasi sertifikat";
        if rec.data_source_note.trim().is_empty() {
            rec.data_source_note = tls_note.to_string();
        } else if !rec.data_source_note.contains("TLS tidak terverifikasi") {
            rec.data_source_note = format!("{} | {tls_note}", rec.data_source_note);
        }
        if rec.server_status.trim().is_empty() {
            rec.server_status = "SSL Bermasalah (Fallback TLS)".to_string();
        }
    }
    for (happened, note) in [
        (
            &site.page_cut,
            "Sebagian halaman melebihi batas ukuran dan tidak dibaca penuh, perlu cek manual",
        ),
        (
            &site.pdf_cut,
            "PDF biaya melebihi batas aman dan tidak dibaca, perlu cek manual",
        ),
        (
            &site.address_blocked,
            "Alamat jaringan lokal atau privat diblokir demi keamanan",
        ),
    ] {
        if happened.load(Ordering::Relaxed) {
            append_source_note(&mut rec, note);
        }
    }
    rec.issn_valid = heuristics::has_valid_issn_pair(&rec.issn, &rec.eissn);
    rec.refresh_activity_status(broken_archive, month::current_local_year());

    // Never persist data fetched over an unverified TLS connection as valid cache.
    if !rec.is_incomplete && !rec.insecure_tls {
        let row = rec.clone();
        with_cache(&cache, move |db| {
            let _ = db.put(&row.website_url, &row);
            if base_root != row.website_url {
                let _ = db.put(&base_root, &row);
            }
        })
        .await;
    }

    rec
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn paid_submission_fee_replaces_free_but_not_the_reverse() {
        let mut rec = JournalRecord::default();
        for text in [
            "No submission fee",
            "Submission fee: USD 10",
            "No submission fee",
        ] {
            apply_submission_fee(&mut rec, apc::parse_submission_fee(text));
        }
        assert_eq!(rec.submission_fee_idr, Some(165_000));
        assert_eq!(rec.submission_fee_currency, "USD");
        assert_eq!(rec.submission_fee_amount, "10");
    }

    #[test]
    fn test_detect_dormant_journal_2020() {
        let mut rec = JournalRecord {
            title: "Jurnal Teknologi Informasi dan Ekonomi (JTIEMB)".to_string(),
            publisher: "Published by Politeknik Negeri Sriwijaya".to_string(),
            issn: "2502-2377".to_string(),
            ..Default::default()
        };
        let html = r#"
        <html><body>
          <nav><a href="/about">navigation.archives</a></nav>
          <div class="cmp_announcements">
            <article class="obj_announcement_summary">
              <h3>Call for Paper Vol. 4 No. 2</h3>
              <div class="date">2020-09-16</div>
            </article>
          </div>
          <div class="current_issue">
            <h2>Vol. 4 No. 1 (2020)</h2>
          </div>
          <footer>Indexed by DOAJ, Copernicus, and Google Scholar</footer>
        </body></html>"#;

        let mut agg = String::new();
        let mut hints = Vec::new();
        let mut broken = false;
        absorb_page(
            &mut rec,
            "https://jurnal.polsri.ac.id/index.php/jtiemb/id",
            html,
            true,
            &mut agg,
            &mut hints,
            &mut broken,
        );
        rec.publisher = sanitize_publisher_name(&rec.publisher);
        rec.issn_valid = heuristics::has_valid_issn_pair(&rec.issn, &rec.eissn);
        rec.refresh_activity_status(broken, 2026);

        assert_eq!(rec.last_issue_year, Some(2020));
        assert!(rec.is_dormant);
        assert!(rec.activity_status.contains("Dorman"));
        assert!(rec.activity_status.contains("2020"));
        assert_eq!(rec.publisher, "Politeknik Negeri Sriwijaya");
        assert!(rec.issn_valid);
        assert!(rec.extra_indexes.contains(&"DOAJ".to_string()));
        assert!(rec.extra_indexes.contains(&"Copernicus".to_string()));
    }

    #[test]
    fn test_bot_protected_does_not_mark_dormant() {
        let mut rec = JournalRecord {
            title: "Jurnal Terproteksi WAF".to_string(),
            bot_protected: true,
            apc_status: "Proteksi Bot (Buka Web)".to_string(),
            ..Default::default()
        };
        rec.refresh_activity_status(false, 2026);
        assert!(!rec.is_dormant);
        assert_eq!(rec.activity_status, "Proteksi Bot (Buka Web)");
    }

    #[test]
    fn test_normalize_journal_home_url_strips_subpaths() {
        assert_eq!(
            normalize_journal_home_url(
                "https://jurnalfebi.uinsa.ac.id/index.php/maliyah/PublicationFees"
            ),
            "https://jurnalfebi.uinsa.ac.id/index.php/maliyah"
        );
        assert_eq!(
            normalize_journal_home_url(
                "https://ejournal.example.ac.id/index.php/jsi/about/editorialPolicies"
            ),
            "https://ejournal.example.ac.id/index.php/jsi"
        );
        assert_eq!(
            normalize_journal_home_url(
                "https://ejournal.example.ac.id/index.php/jsi/about/submissions?lang=id"
            ),
            "https://ejournal.example.ac.id/index.php/jsi"
        );
        assert_eq!(
            normalize_journal_home_url(
                "https://ejournal.example.ac.id/index.php/jsi/issue/current/"
            ),
            "https://ejournal.example.ac.id/index.php/jsi"
        );
    }

    #[test]
    fn test_extract_year_from_oai_and_feed_xml() {
        let oai_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <OAI-PMH xmlns="http://www.openarchives.org/OAI/2.0/">
          <ListIdentifiers>
            <header>
              <identifier>oai:ojs.kampus.ac.id:article/101</identifier>
              <datestamp>2023-08-15T09:22:10Z</datestamp>
            </header>
            <header>
              <identifier>oai:ojs.kampus.ac.id:article/102</identifier>
              <datestamp>2025-02-10T12:00:00Z</datestamp>
            </header>
          </ListIdentifiers>
        </OAI-PMH>"#;
        assert_eq!(extract_year_from_oai_xml(oai_xml), Some(2025));

        let atom_xml = r#"<?xml version="1.0" encoding="utf-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom">
          <title>Jurnal Contoh</title>
          <entry>
            <title>Artikel Pertama</title>
            <updated>2024-11-20T10:00:00Z</updated>
          </entry>
        </feed>"#;
        assert_eq!(extract_year_from_feed_xml(atom_xml), Some(2024));

        let rss_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0">
          <channel>
            <item>
              <title>Artikel 2026</title>
              <pubDate>Mon, 12 Jan 2026 08:00:00 +0000</pubDate>
            </item>
          </channel>
        </rss>"#;
        assert_eq!(extract_year_from_feed_xml(rss_xml), Some(2026));
    }

    #[test]
    fn absorb_page_ignores_announcement_year() {
        let mut rec = JournalRecord::default();
        let html = r#"<div class="obj_announcement_summary">Call for Paper 2026</div><div class="obj_issue_toc"><h2>Vol 3 No 1 (2019)</h2></div>"#;
        absorb_page(
            &mut rec,
            "https://ejournal.example.ac.id/index.php/jsi",
            html,
            true,
            &mut String::new(),
            &mut Vec::new(),
            &mut false,
        );
        assert_eq!(rec.last_issue_year, Some(2019));
    }

    #[test]
    fn absorb_page_announcement_only_leaves_year_none() {
        let mut rec = JournalRecord::default();
        let html = r#"<div class="obj_announcement_summary">Pendaftaran 2026</div>"#;
        absorb_page(
            &mut rec,
            "https://ejournal.example.ac.id/index.php/jsi",
            html,
            true,
            &mut String::new(),
            &mut Vec::new(),
            &mut false,
        );
        assert_eq!(rec.last_issue_year, None);
    }

    #[test]
    fn feed_year_ignores_feed_level_updated() {
        let xml = r#"<feed><updated>2026-12-19T01:00:00Z</updated><entry><updated>2019-05-01T00:00:00Z</updated></entry></feed>"#;
        assert_eq!(extract_year_from_feed_xml(xml), Some(2019));
    }

    #[test]
    fn feed_year_without_entries_is_none() {
        let xml = r#"<feed><updated>2026-12-19T01:00:00Z</updated></feed>"#;
        assert_eq!(extract_year_from_feed_xml(xml), None);
    }

    #[test]
    fn rss_year_ignores_channel_lastbuilddate() {
        let xml = r#"<rss><channel><pubDate>Fri, 19 Dec 2026 08:00:00 +0000</pubDate><item><pubDate>Mon, 03 Jun 2019 08:00:00 +0000</pubDate></item></channel></rss>"#;
        assert_eq!(extract_year_from_feed_xml(xml), Some(2019));
    }

    #[test]
    fn oai_year_rejects_out_of_range() {
        assert_eq!(
            extract_year_from_oai_xml("<datestamp>1999-01-01T00:00:00Z</datestamp>"),
            None
        );
        assert_eq!(
            extract_year_from_oai_xml("<datestamp>2031-01-01T00:00:00Z</datestamp>"),
            None
        );
    }

    #[test]
    fn oai_year_accepts_valid_range() {
        assert_eq!(
            extract_year_from_oai_xml("<datestamp>2018-04-01T00:00:00Z</datestamp>"),
            Some(2018)
        );
    }

    #[test]
    fn append_source_note_is_idempotent() {
        let mut rec = JournalRecord::default();
        append_source_note(&mut rec, "Tahun terbit diperkirakan dari OAI-PMH");
        append_source_note(&mut rec, "Tahun terbit diperkirakan dari OAI-PMH");
        assert_eq!(
            rec.data_source_note
                .matches("Tahun terbit diperkirakan dari OAI-PMH")
                .count(),
            1
        );
    }

    #[test]
    fn rendered_dom_challenge_detected() {
        assert!(rendered_dom_is_challenge("<title>Just a moment...</title>"));
    }

    #[test]
    fn rendered_dom_normal_page_not_challenge() {
        assert!(!rendered_dom_is_challenge(
            "<html><body><h1>Jurnal Informatika</h1></body></html>"
        ));
    }

    #[test]
    fn ocr_free_is_downgraded_to_unknown() {
        assert!(matches!(
            accept_ocr_apc(apc::ApcParsed::Free, true),
            apc::ApcParsed::Unknown
        ));
    }

    #[test]
    fn non_ocr_free_is_kept() {
        assert!(matches!(
            accept_ocr_apc(apc::ApcParsed::Free, false),
            apc::ApcParsed::Free
        ));
    }

    #[test]
    fn ocr_paid_is_kept() {
        let paid = apc::ApcParsed::Paid {
            currency: "IDR".to_string(),
            display: "Rp 750.000".to_string(),
            amount_idr: 750_000,
            raw_amount: "750000".to_string(),
        };
        assert!(matches!(
            accept_ocr_apc(paid, true),
            apc::ApcParsed::Paid {
                amount_idr: 750_000,
                ..
            }
        ));
    }

    type MockPage = (u16, &'static str, u64);

    /// Serve an OJS site on localhost; `route` maps a path to (status, body, delay in ms).
    /// Returns the journal URL and the paths requested so far. Every mock listens on 127.0.0.1,
    /// the only loopback address macOS has, on a port of its own.
    async fn mock_ojs(route: fn(&str) -> MockPage) -> (String, Arc<Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind local mock");
        net_guard::allow_test_server(listener.local_addr().unwrap());
        let url = format!("http://{}/j", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let log = log.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let path = head.split(' ').nth(1).unwrap_or("").to_string();
                    log.lock().unwrap().push(path.clone());
                    let (status, body, delay) = route(&path);
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    let resp = format!(
                        "HTTP/1.1 {status} X\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        (url, seen)
    }

    async fn crawl_mock(url: &str) -> JournalRecord {
        crawl_seed(JournalRecord {
            title: "Jurnal Uji".to_string(),
            website_url: url.to_string(),
            ..Default::default()
        })
        .await
    }

    async fn crawl_seed(seed: JournalRecord) -> JournalRecord {
        deep_enrich_record(
            &crate::scraper::build_http_client(),
            Arc::new(DomainBreaker::new()),
            Arc::new(Mutex::new(None)),
            seed,
            Arc::new(AtomicBool::new(false)),
        )
        .await
    }

    #[tokio::test]
    async fn pasted_private_address_is_refused_with_a_message() {
        for url in [
            "http://127.0.0.1/index.php/j",
            "http://169.254.169.254/latest",
            "http://10.0.0.1/",
            "http://192.168.1.1/",
        ] {
            let err = analyze_single_ojs_url(
                &crate::scraper::build_http_client(),
                Arc::new(DomainBreaker::new()),
                Arc::new(Mutex::new(None)),
                url,
            )
            .await
            .unwrap_err();
            assert!(err.contains("diblokir"), "{url}: {err}");
        }
    }

    #[tokio::test]
    async fn blocked_journal_says_why_instead_of_looking_dead() {
        let rec = crawl_mock("http://10.0.0.1/index.php/j").await;
        assert!(
            rec.server_status.contains("Diblokir"),
            "{}",
            rec.server_status
        );
        assert!(rec.data_source_note.contains("diblokir demi keamanan"));
        assert!(rec.is_incomplete);
    }

    #[tokio::test]
    async fn cut_page_is_read_and_reported() {
        static DEEP: Lazy<String> = Lazy::new(|| {
            format!(
                "<html><body><h1>Jurnal Uji</h1><p>Biaya publikasi: Rp 500.000</p>{}</body></html>",
                "<div>".repeat(3000)
            )
        });
        let (url, _) = mock_ojs(|_| (200, DEEP.as_str(), 0)).await;
        let rec = crawl_mock(&url).await;
        assert_eq!(rec.apc_idr_numeric, Some(500_000));
        assert!(
            rec.data_source_note.contains("melebihi batas ukuran"),
            "{}",
            rec.data_source_note
        );
    }

    #[tokio::test]
    async fn slow_oai_year_wins_over_a_faster_feed() {
        let (url, _) = mock_ojs(|path| match path {
            p if p.contains("/oai") => (200, "<datestamp>2021-04-01T00:00:00Z</datestamp>", 900),
            p if p.contains("feed") || p.contains("Feed") => (
                200,
                "<feed><entry><updated>2024-05-01T00:00:00Z</updated></entry></feed>",
                0,
            ),
            _ => (200, "<html><body>Jurnal</body></html>", 0),
        })
        .await;
        let rec = crawl_mock(&url).await;
        assert_eq!(rec.last_issue_year, Some(2021));
        assert!(rec.data_source_note.contains("OAI-PMH"));
    }

    #[tokio::test]
    async fn first_feed_wins_over_faster_later_feeds() {
        let (url, _) = mock_ojs(|path| match path {
            p if p.contains("WebFeedGatewayPlugin") => (
                200,
                "<feed><entry><updated>2020-05-01T00:00:00Z</updated></entry></feed>",
                900,
            ),
            p if p.contains("/feed") => (
                200,
                "<feed><entry><updated>2024-05-01T00:00:00Z</updated></entry></feed>",
                0,
            ),
            p if p.contains("/oai") => (404, "", 0),
            _ => (200, "<html><body>Jurnal</body></html>", 0),
        })
        .await;
        assert_eq!(crawl_mock(&url).await.last_issue_year, Some(2020));
    }

    #[tokio::test]
    async fn archive_year_makes_oai_and_feeds_unnecessary() {
        let (url, seen) = mock_ojs(|path| match path {
            p if p.contains("/issue/archive") => (200, "<h2>Vol 4 No 2 (Juni 2022)</h2>", 300),
            p if p.contains("/oai") => (200, "<datestamp>2025-04-01T00:00:00Z</datestamp>", 0),
            _ => (200, "<html><body>Jurnal</body></html>", 0),
        })
        .await;
        assert_eq!(crawl_mock(&url).await.last_issue_year, Some(2022));
        let seen = seen.lock().unwrap();
        assert!(!seen.iter().any(|p| p.contains("/oai") || p.contains("eed")));
    }

    #[test]
    fn fee_pages_are_found_among_decoy_links() {
        let html = r##"
            <a href="/index.php/j/article/view/5117">Payment gateway dan biaya sewa</a>
            <a href="/index.php/j/gateway/plugin/WebFeedGatewayPlugin/atom"></a>
            <a href="https://afcglobal.test/">slot</a>
            <a href="https://www.oahucoffee.test/"></a>
            <a href="/index.php/j/announcement/view/87">Pembaruan biaya publikasi</a>
            <a href="/index.php/j/about/editorialPolicies#frequency">Frequency</a>
            <a href="/index.php/j/af">Info</a>
            <a href="/index.php/j/Author_Fees">Authors</a>
            <a href="/index.php/j/pembiayaan#top">Menu</a>"##;
        let links = discover_ojs_links(html, "https://x.test/index.php/j").0;
        let pages: Vec<&str> = links
            .iter()
            .map(|u| u.trim_start_matches("https://x.test/index.php/j/"))
            .collect();
        assert_eq!(
            pages,
            [
                "af",
                "Author_Fees",
                "pembiayaan",
                "announcement/view/87",
                "about/editorialPolicies"
            ]
        );
    }

    #[tokio::test]
    async fn sponsorship_page_is_read_only_while_the_fee_is_unknown() {
        let sponsorship = |seen: &Arc<Mutex<Vec<String>>>| {
            let seen = seen.lock().unwrap();
            seen.iter().any(|p| p.contains("journalSponsorship"))
        };
        let (url, seen) = mock_ojs(|path| match path {
            p if p.contains("journalSponsorship") => {
                (200, "<p>Article Processing Charge: Rp 350.000</p>", 0)
            }
            _ => (200, "<html><body>Jurnal</body></html>", 0),
        })
        .await;
        assert_eq!(crawl_mock(&url).await.publication_fee_idr, Some(350_000));
        assert!(sponsorship(&seen));

        let (url, seen) = mock_ojs(|path| match path {
            "/j" => (200, "<a href='/j/fee'>Author Fees</a>", 0),
            "/j/fee" => (200, "<p>Article Publication: 500.000 (IDR)</p>", 0),
            _ => (200, "<html><body>Jurnal</body></html>", 0),
        })
        .await;
        assert_eq!(crawl_mock(&url).await.publication_fee_idr, Some(500_000));
        assert!(!sponsorship(&seen));
    }

    #[tokio::test]
    async fn fee_is_read_although_the_homepage_times_out() {
        let (url, _) = mock_ojs(|path| match path {
            "/j" => (200, "late", 60_000),
            "/j/about/submissions" => (200, "<a href='/j/fee'>Author Fees</a>", 0),
            "/j/fee" => (200, "<p>Article Publication: 500.000 (IDR)</p>", 0),
            _ => (404, "", 0),
        })
        .await;
        let rec = crawl_mock(&url).await;
        assert_eq!(rec.publication_fee_idr, Some(500_000));
        assert!(rec
            .data_source_note
            .contains("Beranda situs terlalu lambat"));
        // Not everything was read, so the next online search has to try again.
        assert!(rec.is_incomplete);
    }

    /// A journal as DOAJ lists it: a fee of Rp 800.000.
    fn listed_in_doaj(url: &str) -> JournalRecord {
        JournalRecord {
            title: "Jurnal Uji".to_string(),
            website_url: url.to_string(),
            apc_status: "Rp 800.000".to_string(),
            publication_fee: "Rp 800.000".to_string(),
            publication_fee_idr: Some(800_000),
            apc_idr_numeric: Some(800_000),
            apc_evidence: "DOAJ APC: IDR 800000".to_string(),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn website_fee_replaces_the_doaj_fee() {
        let (url, _) = mock_ojs(|path| match path {
            "/j" => (200, "<a href='/j/fee'>Author Fees</a>", 0),
            "/j/fee" => (200, "<p>Article Publication: 1.000.000 (IDR)</p>", 0),
            _ => (404, "", 0),
        })
        .await;
        let rec = crawl_seed(listed_in_doaj(&url)).await;
        assert_eq!(rec.publication_fee_idr, Some(1_000_000));
        assert!(!rec.fee_is_from_directory());

        let (url, _) = mock_ojs(|_| {
            (
                200,
                "<p>This journal does not charge any publication fee.</p>",
                0,
            )
        })
        .await;
        let rec = crawl_seed(listed_in_doaj(&url)).await;
        assert_eq!(rec.apc_category(), "free");
    }

    #[tokio::test]
    async fn doaj_fee_stays_when_the_website_says_nothing_or_fails() {
        let (silent, _) = mock_ojs(|_| (200, "<html>Jurnal</html>", 0)).await;
        let (blocked, _) = mock_ojs(|_| (403, "Forbidden", 0)).await;
        let (broken, _) = mock_ojs(|_| (500, "Error", 0)).await;
        for url in [silent, blocked, broken] {
            let rec = crawl_seed(listed_in_doaj(&url)).await;
            assert_eq!(rec.publication_fee_idr, Some(800_000), "{}", rec.apc_status);
            assert_eq!(rec.apc_status, "Rp 800.000");
            assert!(rec.fee_is_from_directory());
        }
    }

    /// The archive also holds the publication months, so a known year is no reason to skip it.
    #[tokio::test]
    async fn archive_is_still_read_for_months_when_the_year_is_known() {
        let (url, _) = mock_ojs(|path| match path {
            "/j" => (200, "<div class='current_issue'>Vol 5 No 1 (2025)</div>", 0),
            p if p.contains("/issue/archive") => (
                200,
                "<h2>Vol 4 No 2 (Desember 2024)</h2><h2>Vol 4 No 1 (Juni 2024)</h2>",
                0,
            ),
            _ => (404, "", 0),
        })
        .await;
        let rec = crawl_mock(&url).await;
        assert_eq!(rec.last_issue_year, Some(2025));
        assert_eq!(rec.publish_month_nums, vec![6, 12]);
    }

    /// One journal of a batch fails at each possible moment: none may be missing afterwards.
    #[tokio::test]
    async fn journal_that_panics_stays_in_the_results_for_a_manual_check() {
        let mut set = tokio::task::JoinSet::new();
        for i in 0..6 {
            let original = JournalRecord {
                title: format!("Jurnal {i}"),
                apc_status: if i == 2 { "Gratis (Rp 0)" } else { APC_UNKNOWN }.to_string(),
                ..Default::default()
            };
            let mut checked = original.clone();
            set.spawn(keep_on_panic(original, async move {
                assert!(i != 1, "fails before the first request");
                tokio::time::sleep(Duration::from_millis(20)).await;
                assert!(i != 2 && i != 3, "fails while reading a page");
                checked.apc_status = "Rp 500.000".to_string();
                checked
            }));
        }
        let mut recs = set.join_all().await;
        recs.sort_by(|a, b| a.title.cmp(&b.title));

        let fees: Vec<&str> = recs.iter().map(|r| r.apc_status.as_str()).collect();
        assert_eq!(
            fees,
            [
                "Rp 500.000",
                "Perlu Cek Manual",
                "Gratis (Rp 0)",
                "Perlu Cek Manual",
                "Rp 500.000",
                "Rp 500.000",
            ]
        );
        for failed in &recs[1..=3] {
            assert!(failed.is_incomplete);
            assert!(failed.data_source_note.contains("Perlu Cek Manual"));
            assert_eq!(failed.apc_category() == "free", failed.title == "Jurnal 2");
        }
        assert!(!recs[0].is_incomplete && recs[0].data_source_note.is_empty());
        assert!(!crate::error::panic_is_handled());
    }
}

#[cfg(test)]
mod quick_url_tests {
    use super::normalize_journal_url;

    #[test]
    fn keeps_query_string_exactly_as_pasted() {
        for raw in [
            "https://example.com/?uji=1&tanda=2",
            "jurnal.kampus.ac.id/index.php/x?a=1&b=2#bagian",
        ] {
            let (normalized, parsed) = normalize_journal_url(raw).unwrap();
            assert_eq!(
                parsed.query(),
                raw.split_once('?')
                    .map(|(_, q)| q.split('#').next().unwrap())
            );
            assert!(normalized.contains(parsed.query().unwrap()));
        }
        assert_eq!(
            normalize_journal_url("https://example.com/?uji=1&tanda=2")
                .unwrap()
                .0,
            "https://example.com/?uji=1&tanda=2"
        );
    }

    #[test]
    fn rejects_script_and_local_schemes_even_with_query() {
        for bad in [
            "javascript:alert(1)//?x=1&y=2",
            "file:///C:/Windows/win.ini?x=1&y=2",
            "data:text/html,<b>x</b>?a=1&b=2",
            "  ",
        ] {
            assert!(normalize_journal_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn accepts_web_addresses_only() {
        for ok in [
            "https://jurnal.kampus.ac.id/index.php/x",
            "HTTP://journal.example.org",
            "jurnal.kampus.ac.id/index.php/x?a=1&b=2",
            "http://103.10.20.30/ojs",
        ] {
            assert!(normalize_journal_url(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "bukan-url",
            "dua kata.com",
            "ftp://jurnal.kampus.ac.id",
            "file:///C:/x",
            "javascript:alert(1)",
            "mailto:redaksi@kampus.ac.id",
            "123",
            "1.5",
            "https://",
            "https://jurnal..ac.id",
        ] {
            assert!(normalize_journal_url(bad).is_err(), "{bad}");
        }
        assert_eq!(
            normalize_journal_url("HTTP://journal.example.org")
                .unwrap()
                .0,
            "http://journal.example.org"
        );
    }
}
