//! Concurrent Portal Garuda scraper (`garuda.kemdiktisaintek.go.id/journal`).

use crate::config::{CACHE_VERSION, GARUDA_BASE_URL, GARUDA_JOURNAL_URL, INFO_NOT_FOUND};
use crate::models::JournalRecord;
use crate::parser::focus::normalize_focus_and_scope;
use crate::scraper::dedup::normalize_ojs_root_url;
use crate::scraper::{
    classify_first_page, fetch_portal_first_page, safe_fetch_html_with_budget,
    sanitize_publisher_name, DomainBreaker, PortalHealth,
};
use once_cell::sync::Lazy;
use regex::Regex;
use scraper::{ElementRef, Html, Selector};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

static RE_PAGE_PARAM: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"[?&]page=(\d+)").expect("valid regex"));
static RE_ISSN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\b(\d{4}[-\s]?[0-9Xx]{4})\b").expect("valid regex"));
// A rank counts only next to an accreditation word: "Sinta 4", "Akreditasi: S2", "S3 Accredited".
// "S2" alone is also a degree, as in "Program Magister S2".
static RE_LABELLED_RANK: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?ix)\b(?:
            (?:sinta|peringkat)[\s:()\-]*S?\s*([1-6])
            | (?:(?:ter)?akreditasi|accredit\w*)[\s:()\-]*
              (?:(?:nasional|national|sinta|peringkat|grade|rank)[\s:()\-]*)*S([1-6])
            | S([1-6])[\s:()\-]*(?:sinta|accredited|terakreditasi)
        )\b",
    )
    .expect("valid regex")
});
static RE_RANK_BADGE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)^\s*S([1-6])\s*$").expect("valid regex"));

/// Accreditation rank of a listing row, read outside the journal title and its subjects.
/// A bare "S2" counts only when it is the whole text of its own element, like a badge.
fn listing_sinta_rank(row: ElementRef) -> Option<String> {
    let sel_a = Selector::parse("a[href]").ok()?;
    let mut title_seen = false;
    let skipped: Vec<_> = row
        .select(&sel_a)
        .filter(|a| {
            let href = a.value().attr("href").unwrap_or("");
            let is_title = !title_seen && href.contains("/journal/view/");
            title_seen |= is_title;
            is_title || href.contains("/subject")
        })
        .map(|a| a.id())
        .collect();
    let texts: Vec<&str> = row
        .descendants()
        .filter(|n| !n.ancestors().any(|p| skipped.contains(&p.id())))
        .filter_map(|n| n.value().as_text().map(|t| &**t))
        .collect();

    let joined = texts.join(" ");
    let labelled = RE_LABELLED_RANK
        .captures(&joined)
        .and_then(|c| c.iter().skip(1).flatten().next());
    labelled
        .map(|m| m.as_str())
        .or_else(|| {
            texts
                .iter()
                .find_map(|t| RE_RANK_BADGE.captures(t)?.get(1).map(|m| m.as_str()))
        })
        .map(str::to_string)
}

fn clean_issn(raw: &str) -> String {
    let d: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_uppercase();
    if d.len() == 8 {
        format!("{}-{}", &d[..4], &d[4..])
    } else {
        INFO_NOT_FOUND.to_string()
    }
}

pub fn extract_garuda_last_page(html: &str) -> Option<usize> {
    let doc = Html::parse_document(html);
    let sel = Selector::parse("a[href*='page=']").ok()?;
    let mut max_p = 1usize;
    let mut saw_any = false;
    for a in doc.select(&sel) {
        if let Some(href) = a.value().attr("href") {
            if let Some(cap) = RE_PAGE_PARAM.captures(href) {
                if let Ok(p) = cap[1].parse::<usize>() {
                    max_p = max_p.max(p);
                    saw_any = true;
                }
            }
        }
    }
    saw_any.then_some(max_p)
}

pub fn parse_garuda_listing(html: &str) -> Vec<JournalRecord> {
    let doc = Html::parse_document(html);
    let sel_row = Selector::parse("table.ui.table tr, table tr").unwrap();
    let sel_td = Selector::parse("td").unwrap();
    let sel_a = Selector::parse("a[href]").unwrap();

    let mut out = Vec::new();
    for row in doc.select(&sel_row) {
        let cells: Vec<_> = row.select(&sel_td).collect();
        if cells.is_empty() {
            continue;
        }
        let mut title = String::new();
        let mut garuda_url = String::new();
        let mut website_url = String::new();
        let mut subjects = Vec::new();

        for a in row.select(&sel_a) {
            let href = a.value().attr("href").unwrap_or("").trim();
            let txt = a.text().collect::<Vec<_>>().join(" ").trim().to_string();
            if href.contains("/journal/view/") && title.is_empty() {
                title = txt;
                garuda_url = if href.starts_with('/') {
                    format!("{GARUDA_BASE_URL}{href}")
                } else {
                    href.to_string()
                };
            } else if href.starts_with("http")
                && !href.contains("kemdiktisaintek.go.id")
                && website_url.is_empty()
            {
                website_url = normalize_ojs_root_url(href);
            } else if href.contains("/subject") && !txt.is_empty() && !subjects.contains(&txt) {
                subjects.push(txt);
            }
        }

        if title.is_empty() {
            continue;
        }

        let row_text = row.text().collect::<Vec<_>>().join(" ");
        let publisher = cells
            .get(1)
            .map(|c| sanitize_publisher_name(&c.text().collect::<Vec<_>>().join(" ")))
            .filter(|s| !s.is_empty() && s.len() < 160)
            .unwrap_or_default();

        let issns: Vec<String> = RE_ISSN
            .captures_iter(&row_text)
            .map(|c| clean_issn(&c[1]))
            .filter(|s| s != INFO_NOT_FOUND)
            .collect();
        let issn = issns
            .first()
            .cloned()
            .unwrap_or_else(|| INFO_NOT_FOUND.to_string());
        let eissn = issns
            .get(1)
            .cloned()
            .unwrap_or_else(|| INFO_NOT_FOUND.to_string());

        let sinta_score = listing_sinta_rank(row)
            .map(|rank| format!("Sinta {rank}"))
            .unwrap_or_else(|| INFO_NOT_FOUND.to_string());

        let subject_area = if subjects.is_empty() {
            "Umum".to_string()
        } else {
            subjects.join(", ")
        };

        out.push(JournalRecord {
            title,
            publisher,
            issn,
            eissn,
            garuda_url,
            website_url,
            sinta_score,
            subject_area,
            source_portal: "Garuda".to_string(),
            cache_version: CACHE_VERSION.to_string(),
            ..Default::default()
        });
    }
    out
}

pub async fn resolve_garuda_detail(
    client: &reqwest::Client,
    breaker: &DomainBreaker,
    rec: &mut JournalRecord,
) {
    if !rec
        .garuda_url
        .contains("garuda.kemdiktisaintek.go.id/journal/view")
    {
        return;
    }
    let timeout = Duration::from_secs(6);
    let deadline = tokio::time::Instant::now() + timeout;
    let Ok(out) = safe_fetch_html_with_budget(
        client,
        breaker,
        &rec.garuda_url,
        timeout,
        None,
        None,
        Some(deadline),
    )
    .await
    else {
        return;
    };
    if out.status != 200 || out.cloudflare_blocked {
        return;
    }
    let doc = Html::parse_document(&out.html);
    if let Ok(sel_a) = Selector::parse("a[href]") {
        for a in doc.select(&sel_a) {
            let txt = a
                .text()
                .collect::<Vec<_>>()
                .join(" ")
                .trim()
                .to_ascii_lowercase();
            let mut h = a.value().attr("href").unwrap_or("").trim().to_string();
            if h.starts_with("//") {
                h = format!("https:{h}");
            }
            if matches!(
                txt.as_str(),
                "home page" | "website" | "editor url" | "portal" | "ojs"
            ) && h.starts_with("http")
                && !h.contains("kemdiktisaintek")
            {
                rec.website_url = normalize_ojs_root_url(&h);
                break;
            }
        }
    }

    if rec.focus_and_scope.trim().is_empty() || rec.focus_and_scope == INFO_NOT_FOUND {
        if let Ok(sel_desc) = Selector::parse("div.j-meta-desc") {
            if let Some(el) = doc.select(&sel_desc).next() {
                let txt = el.text().collect::<Vec<_>>().join(" ");
                let norm = normalize_focus_and_scope(&txt);
                if norm != INFO_NOT_FOUND {
                    rec.focus_and_scope = norm;
                }
            }
        }
    }

    if let Ok(sel_sub) = Selector::parse("div.j-meta-subject") {
        if let Some(el) = doc.select(&sel_sub).next() {
            let subj = el.text().collect::<Vec<_>>().join(" ").trim().to_string();
            if !subj.is_empty() {
                rec.subject_area = subj;
            }
        }
    }
    if rec.publisher.trim().is_empty() {
        if let Ok(sel_pub) = Selector::parse("div.j-meta-pub") {
            if let Some(el) = doc.select(&sel_pub).next() {
                rec.publisher = sanitize_publisher_name(&el.text().collect::<Vec<_>>().join(" "));
            }
        }
    }
}

/// Fill in the journal website of Garuda records that the listing did not give. One request per
/// record, so call it only on the records that will be crawled.
pub async fn resolve_missing_websites<F>(
    client: &reqwest::Client,
    breaker: Arc<DomainBreaker>,
    records: &mut [JournalRecord],
    on_done: F,
) where
    F: Fn(usize, usize),
{
    let sem = Arc::new(Semaphore::new(12));
    let mut set = JoinSet::new();
    for (idx, rec) in records.iter().enumerate() {
        if rec.website_url.starts_with("http") || !rec.garuda_url.contains("/journal/view/") {
            continue;
        }
        let c = client.clone();
        let br = breaker.clone();
        let sem_c = sem.clone();
        let mut rec = rec.clone();
        set.spawn(async move {
            if let Ok(_p) = sem_c.acquire().await {
                resolve_garuda_detail(&c, &br, &mut rec).await;
            }
            (idx, rec)
        });
    }

    let total = set.len();
    let mut done = 0;
    while let Some(joined) = set.join_next().await {
        if let Ok((idx, rec)) = joined {
            records[idx] = rec;
        }
        done += 1;
        on_done(done, total);
    }
}

pub async fn scrape_garuda<F>(
    client: &reqwest::Client,
    breaker: Arc<DomainBreaker>,
    keyword: &str,
    sinta_ranks: &[u8],
    pool_target: usize,
    cancel_flag: Arc<AtomicBool>,
    on_page: F,
) -> (Vec<JournalRecord>, PortalHealth)
where
    F: Fn(usize, usize, &str) + Send + Sync + 'static,
{
    let on_page = Arc::new(on_page);
    let url1 = format!(
        "{GARUDA_JOURNAL_URL}?q={}&page=1",
        urlencoding::encode(keyword)
    );
    let p1 = match fetch_portal_first_page(client, &breaker, &url1, Duration::from_secs(12)).await {
        Ok(p) => p,
        Err(health) => return (Vec::new(), health),
    };
    if p1.status != 200 || p1.cloudflare_blocked {
        return (
            Vec::new(),
            classify_first_page(p1.status, p1.cloudflare_blocked, 0, &p1.html),
        );
    }

    let mut all = parse_garuda_listing(&p1.html);
    if all.is_empty() {
        return (
            Vec::new(),
            classify_first_page(p1.status, p1.cloudflare_blocked, 0, &p1.html),
        );
    }

    let per_page = all.len().max(5);
    let mut pages_needed =
        pool_target.div_ceil(per_page) + if sinta_ranks.is_empty() { 2 } else { 4 };
    pages_needed = pages_needed.clamp(3, 80);
    if let Some(last_p) = extract_garuda_last_page(&p1.html) {
        pages_needed = pages_needed.min(last_p.max(1));
    }

    on_page(
        1,
        pages_needed,
        &format!("Garuda '{keyword}' Hal. 1/{pages_needed}"),
    );

    if pages_needed > 1 && all.len() < pool_target && !cancel_flag.load(Ordering::Relaxed) {
        let sem = Arc::new(Semaphore::new(8));
        let done_ctr = Arc::new(AtomicUsize::new(1));
        let mut set = JoinSet::new();

        for page in 2..=pages_needed {
            if cancel_flag.load(Ordering::Relaxed) {
                break;
            }
            let c = client.clone();
            let br = breaker.clone();
            let kw = keyword.to_string();
            let sem_c = sem.clone();
            let cf_cancel = cancel_flag.clone();
            let ctr = done_ctr.clone();
            let cb = on_page.clone();

            set.spawn(async move {
                let _permit = sem_c.acquire().await.ok()?;
                if cf_cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let url = format!(
                    "{GARUDA_JOURNAL_URL}?q={}&page={page}",
                    urlencoding::encode(&kw)
                );
                let timeout = Duration::from_secs(12);
                let deadline = tokio::time::Instant::now() + timeout;
                let res =
                    safe_fetch_html_with_budget(&c, &br, &url, timeout, None, None, Some(deadline))
                        .await
                        .ok()?;
                let d = ctr.fetch_add(1, Ordering::Relaxed) + 1;
                cb(
                    d.min(pages_needed),
                    pages_needed,
                    &format!("Garuda '{kw}' Hal. {d}/{pages_needed}"),
                );
                if res.status == 200 && !res.cloudflare_blocked {
                    Some((page, parse_garuda_listing(&res.html)))
                } else {
                    Some((page, Vec::new()))
                }
            });
        }

        let mut batches = Vec::new();
        while let Some(joined) = set.join_next().await {
            if let Ok(Some((p, rows))) = joined {
                if !rows.is_empty() {
                    batches.push((p, rows));
                }
            }
        }
        batches.sort_by_key(|(p, _)| *p);
        for (_, rows) in batches {
            all.extend(rows);
            if all.len() >= pool_target {
                break;
            }
        }
    }

    all.truncate(pool_target);
    (all, PortalHealth::Ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_garuda_listing_and_pagination_parser() {
        let html = r#"
        <table class="ui table">
          <tr>
            <td><a href="/journal/view/421">Jurnal Informatika Kampus</a><a href="/subject/5">Computer Science</a></td>
            <td>Institut Teknologi Tes</td>
            <td>ISSN: 2442-1234 E-ISSN: 2548-5678 Sinta 4</td>
          </tr>
        </table>
        <a href="/journal?q=informatika&page=12">Last</a>"#;
        assert_eq!(extract_garuda_last_page(html), Some(12));
        let parsed = parse_garuda_listing(html);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].title, "Jurnal Informatika Kampus");
        assert_eq!(parsed[0].sinta_score, "Sinta 4");
        assert_eq!(parsed[0].issn, "2442-1234");
    }

    fn rank_of(title: &str, publisher: &str, info: &str) -> Option<u8> {
        let html = format!(
            r#"<table><tr><td><a href="/journal/view/1">{title}</a><a href="/subject/5">Magister S3</a></td>
            <td>{publisher}</td><td>ISSN: 2442-1234 {info}</td></tr></table>"#
        );
        parse_garuda_listing(&html)[0].sinta_rank_num()
    }

    #[test]
    fn degree_names_are_not_accreditation_ranks() {
        for title in [
            "Jurnal Pendidikan S2",
            "Program Magister S2",
            "Kajian Sinta 2 dan Publikasi",
            "Jurnal <i>S2</i>",
        ] {
            assert_eq!(rank_of(title, "Universitas Tes", ""), None, "{title}");
            assert_eq!(
                rank_of(title, "Universitas Tes", "Sinta 4"),
                Some(4),
                "{title}"
            );
        }
        for publisher in [
            "Program Studi S2 Manajemen",
            "Prodi Pendidikan Matematika S2",
        ] {
            assert_eq!(rank_of("Jurnal Manajemen", publisher, ""), None);
        }
        for info in ["Akreditasi 2 Januari 2024", "Terakreditasi 2024", "S2"] {
            assert_eq!(rank_of("Jurnal A", "Kampus", info), None, "{info}");
        }
    }

    #[test]
    fn labelled_ranks_and_badges_are_read() {
        for (info, rank) in [
            ("Sinta 4", 4),
            ("SINTA4", 4),
            ("<span>Sinta</span> <b>3</b>", 3),
            ("Sinta: S1", 1),
            ("Akreditasi: S2", 2),
            ("Terakreditasi Nasional Peringkat 5", 5),
            ("Accreditation Sinta S6", 6),
            ("S3 Accredited", 3),
            (r#"<span class="label">S2</span>"#, 2),
        ] {
            assert_eq!(
                rank_of("Jurnal Pendidikan S1", "Kampus", info),
                Some(rank),
                "{info}"
            );
        }
    }
}
