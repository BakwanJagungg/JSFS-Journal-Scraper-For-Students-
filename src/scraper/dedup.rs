//! Cross-source deduplication and record merger (SINTA + Garuda).

use crate::config::INFO_NOT_FOUND;
use crate::models::JournalRecord;
use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::HashMap;
use url::Url;

static RE_NON_ALNUM: Lazy<Regex> = Lazy::new(|| Regex::new(r"[^a-z0-9\s]").expect("valid regex"));
static RE_WS: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").expect("valid regex"));

pub fn normalize_issn_key(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_uppercase();
    let b = clean.as_bytes();
    let well_formed = b.len() == 8
        && b[..7].iter().all(u8::is_ascii_digit)
        && (b[7].is_ascii_digit() || b[7] == b'X');
    if well_formed {
        clean
    } else {
        String::new()
    }
}

/// True when both records carry a well-formed ISSN/E-ISSN and share none of them.
/// P-ISSN and E-ISSN are compared as one set because portals often swap the two fields.
pub(crate) fn issn_conflict(a: &JournalRecord, b: &JournalRecord) -> bool {
    let keys = |r: &JournalRecord| {
        [normalize_issn_key(&r.issn), normalize_issn_key(&r.eissn)]
            .into_iter()
            .filter(|k| !k.is_empty())
            .collect::<Vec<_>>()
    };
    let (ka, kb) = (keys(a), keys(b));
    !ka.is_empty() && !kb.is_empty() && !ka.iter().any(|k| kb.contains(k))
}

pub fn normalize_title_key(title: &str) -> String {
    let low = title.to_ascii_lowercase();
    let alnum = RE_NON_ALNUM.replace_all(&low, " ");
    let collapsed = RE_WS.replace_all(&alnum, " ");
    let mut kept = Vec::new();
    for w in collapsed.split_whitespace() {
        if !matches!(w, "jurnal" | "journal" | "of" | "the" | "and" | "dan") {
            kept.push(w);
        }
    }
    if kept.is_empty() {
        RE_WS.replace_all(&alnum, " ").trim().to_string()
    } else {
        kept.join(" ")
    }
}

pub fn normalize_ojs_root_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || !trimmed.starts_with("http") {
        return trimmed.to_string();
    }
    if let Ok(mut u) = Url::parse(trimmed) {
        u.set_query(None);
        u.set_fragment(None);
        let path = u.path().trim_end_matches('/').to_string();
        let clean_path = if let Some(p) = path.strip_suffix("/index") {
            p.to_string()
        } else {
            path
        };
        u.set_path(&clean_path);
        return u.to_string().trim_end_matches('/').to_string();
    }
    trimmed.to_string()
}

fn is_empty_field(val: &str) -> bool {
    let t = val.trim();
    t.is_empty() || t == INFO_NOT_FOUND || t == "-"
}

/// Bring a cached record up to date with what the portals say now. Returns true when it changed.
/// Accreditation moves over time (S3 becomes S2), so a valid portal rank replaces the cached one.
/// SINTA is the authority: its rank replaces any other, while a Garuda rank only fills an empty
/// one or replaces one that also came from Garuda.
pub fn adopt_portal_data(cached: &mut JournalRecord, portal: &JournalRecord) -> bool {
    if issn_conflict(cached, portal) {
        return false;
    }
    let mut changed = false;
    if let Some(rank) = portal.sinta_rank_num() {
        let from_sinta = portal.source_portal.contains("SINTA");
        let cached_rank = cached.sinta_rank_num();
        let cached_from_sinta = cached.source_portal.contains("SINTA");
        let may_replace = from_sinta
            || cached_rank.is_none()
            || (!cached_from_sinta && cached.source_portal.contains("Garuda"));
        if may_replace && cached_rank != Some(rank) {
            cached.sinta_score = portal.sinta_score.clone();
            changed = true;
        }
        // Remember that SINTA has spoken, so that a later Garuda row cannot undo it.
        if from_sinta && !cached_from_sinta {
            if cached.source_portal.is_empty() {
                cached.source_portal = "SINTA".to_string();
            } else {
                cached.source_portal.push_str(" + SINTA");
            }
            changed = true;
        }
    }
    for (old, new) in [
        (&mut cached.sinta_url, &portal.sinta_url),
        (&mut cached.garuda_url, &portal.garuda_url),
    ] {
        if old.is_empty() && !new.is_empty() {
            old.clone_from(new);
            changed = true;
        }
    }
    changed
}

fn merge_into(dst: &mut JournalRecord, src: JournalRecord) {
    let src_has_sinta = src.sinta_rank_num().is_some();
    let src_quartile_rank = src.quartile_rank_num();
    let src_apc_known = src.apc_category() != "unknown";
    let dst_paid =
        dst.apc_category() == "paid" || dst.resolved_apc_idr_numeric().is_some_and(|v| v > 0);
    let src_paid =
        src.apc_category() == "paid" || src.resolved_apc_idr_numeric().is_some_and(|v| v > 0);

    dst.is_international = dst.is_international || src.is_international;
    if let Some(src_q) = src_quartile_rank {
        let take_src_q = dst.quartile_rank_num().is_none_or(|dst_q| src_q < dst_q);
        if take_src_q {
            dst.quartile.clone_from(&src.quartile);
        }
    }
    // The journal's website beats DOAJ and OpenAlex. Between two sources of one kind, a paid fee
    // beats a free statement.
    let src_wins = if dst.apc_category() == "unknown" {
        src_apc_known
    } else if dst.fee_is_from_directory() != src.fee_is_from_directory() {
        src_apc_known && dst.fee_is_from_directory()
    } else {
        !dst_paid && src_paid
    };
    if src_wins {
        dst.set_fee_from(&src);
        if dst.apc_raw_text.is_empty() && !src.apc_raw_text.is_empty() {
            dst.apc_raw_text = src.apc_raw_text;
        }
    }
    if dst.last_issue_year.is_none() && src.last_issue_year.is_some() {
        dst.last_issue_year = src.last_issue_year;
        dst.activity_status = src.activity_status;
        dst.is_dormant = src.is_dormant;
    }

    if is_empty_field(&dst.publisher) && !is_empty_field(&src.publisher) {
        dst.publisher = src.publisher;
    }
    if is_empty_field(&dst.issn) && !is_empty_field(&src.issn) {
        dst.issn = src.issn;
    }
    if is_empty_field(&dst.eissn) && !is_empty_field(&src.eissn) {
        dst.eissn = src.eissn;
    }
    if dst.garuda_url.is_empty() && !src.garuda_url.is_empty() {
        dst.garuda_url = src.garuda_url;
    }
    if dst.sinta_rank_num().is_none() && src_has_sinta {
        dst.sinta_score = src.sinta_score;
    }
    if dst.sinta_url.is_empty() && !src.sinta_url.is_empty() {
        dst.sinta_url = src.sinta_url;
    }
    if (!dst.website_url.starts_with("http") || dst.website_url.contains("kemdiktisaintek.go.id"))
        && src.website_url.starts_with("http")
        && !src.website_url.contains("kemdiktisaintek.go.id")
    {
        dst.website_url = src.website_url;
    }
    if !is_empty_field(&src.subject_area) {
        if is_empty_field(&dst.subject_area) {
            dst.subject_area = src.subject_area;
        } else if !dst
            .subject_area
            .to_ascii_lowercase()
            .contains(&src.subject_area.to_ascii_lowercase())
        {
            dst.subject_area = format!("{}, {}", dst.subject_area, src.subject_area);
        }
    }
    if is_empty_field(&dst.focus_and_scope) && !is_empty_field(&src.focus_and_scope) {
        dst.focus_and_scope = src.focus_and_scope;
    }
    if !dst.source_portal.is_empty()
        && !src.source_portal.is_empty()
        && !dst.source_portal.contains(&src.source_portal)
    {
        dst.source_portal = format!("{} + {}", dst.source_portal, src.source_portal);
    }
    if dst.submission_fee_idr.is_none() && src.submission_fee_idr.is_some() {
        dst.submission_fee_idr = src.submission_fee_idr;
        dst.submission_fee_currency = src.submission_fee_currency;
        dst.submission_fee_amount = src.submission_fee_amount;
    }
    dst.bot_protected = dst.bot_protected || src.bot_protected;
    dst.issn_valid = dst.issn_valid || src.issn_valid;
    for idx_name in src.extra_indexes {
        if !dst
            .extra_indexes
            .iter()
            .any(|x| x.eq_ignore_ascii_case(&idx_name))
        {
            dst.extra_indexes.push(idx_name);
        }
    }
    if dst.turnaround_weeks.is_none() && src.turnaround_weeks.is_some() {
        dst.turnaround_weeks = src.turnaround_weeks;
        dst.turnaround_days = src.turnaround_days;
        dst.turnaround_label = src.turnaround_label;
    } else if dst.turnaround_days.is_none() && src.turnaround_days.is_some() {
        dst.turnaround_days = src.turnaround_days;
        if dst.turnaround_label.trim().is_empty() && !src.turnaround_label.trim().is_empty() {
            dst.turnaround_label = src.turnaround_label;
        }
    }
    if dst.publish_month_nums.is_empty() && !src.publish_month_nums.is_empty() {
        dst.publish_month_nums = src.publish_month_nums;
        dst.publish_months = src.publish_months;
        if dst.publish_schedule.is_empty() {
            dst.publish_schedule = src.publish_schedule;
        }
        if dst.next_issue_estimate.is_empty() {
            dst.next_issue_estimate = src.next_issue_estimate;
        }
    }
    if dst.citation_style.is_none() && src.citation_style.is_some() {
        dst.citation_style = src.citation_style;
    }
    if dst.word_limit.is_none() && src.word_limit.is_some() {
        dst.word_limit = src.word_limit;
    }
    if is_empty_field(&dst.email) && !is_empty_field(&src.email) {
        dst.email = src.email;
    }
    if is_empty_field(&dst.phone) && !is_empty_field(&src.phone) {
        dst.phone = src.phone;
    }
    if dst.data_source_note.trim().is_empty() && !src.data_source_note.trim().is_empty() {
        dst.data_source_note = src.data_source_note;
    }
    // A merged record is only as trustworthy as its least-verified source.
    dst.insecure_tls |= src.insecure_tls;
    if dst.article_languages.is_empty() && !src.article_languages.is_empty() {
        dst.article_languages = src.article_languages;
    }
    if dst.template_url.is_none() && src.template_url.is_some() {
        dst.template_url = src.template_url;
    }
    if dst.risk_warning.is_none() && src.risk_warning.is_some() {
        dst.risk_warning = src.risk_warning;
    }
    if dst.max_similarity_pct.is_none() && src.max_similarity_pct.is_some() {
        dst.max_similarity_pct = src.max_similarity_pct;
    }
    if dst.editor_in_chief.is_none() && src.editor_in_chief.is_some() {
        dst.editor_in_chief = src.editor_in_chief;
    }
    if dst.submission_open.is_none() && src.submission_open.is_some() {
        dst.submission_open = src.submission_open;
    }
    if dst.cited_by_count.is_none() && src.cited_by_count.is_some() {
        dst.cited_by_count = src.cited_by_count;
    }
    if dst.works_count.is_none() && src.works_count.is_some() {
        dst.works_count = src.works_count;
    }
}

/// Deduplicate raw candidate pool across E-ISSN, P-ISSN, canonical title, and normalized OJS URL.
/// Records whose valid ISSNs differ are never merged, even with identical titles or URLs.
pub fn deduplicate_and_merge(entries: Vec<JournalRecord>) -> Vec<JournalRecord> {
    // The second pass joins P-ISSN-only and E-ISSN-only entries once a later record linked both.
    let mut merged = merge_pass(merge_pass(entries));

    for rec in &mut merged {
        rec.issn_valid = crate::parser::heuristics::has_valid_issn_pair(&rec.issn, &rec.eissn);
        if rec.source_portal.contains("DOAJ") && !rec.extra_indexes.iter().any(|x| x == "DOAJ") {
            rec.extra_indexes.push("DOAJ".to_string());
        }
    }

    merged
}

fn merge_pass(entries: Vec<JournalRecord>) -> Vec<JournalRecord> {
    let mut merged: Vec<JournalRecord> = Vec::with_capacity(entries.len());
    let mut issn_map: HashMap<String, usize> = HashMap::new();
    let mut url_map: HashMap<String, Vec<usize>> = HashMap::new();
    let mut title_map: HashMap<String, Vec<usize>> = HashMap::new();

    for rec in entries {
        let p_key = normalize_issn_key(&rec.issn);
        let e_key = normalize_issn_key(&rec.eissn);
        let u_key = {
            let norm = normalize_ojs_root_url(&rec.website_url).to_ascii_lowercase();
            if norm.starts_with("http") && !norm.contains("kemdiktisaintek.go.id") {
                norm
            } else {
                String::new()
            }
        };
        let t_key = normalize_title_key(&rec.title);

        let compatible = |map: &HashMap<String, Vec<usize>>, key: &str| -> Vec<usize> {
            map.get(key)
                .into_iter()
                .flatten()
                .copied()
                .filter(|&i| !issn_conflict(&merged[i], &rec))
                .collect()
        };
        let title_hits = compatible(&title_map, &t_key);

        let existing_idx = issn_map
            .get(&e_key)
            .or_else(|| issn_map.get(&p_key))
            .copied()
            .or_else(|| compatible(&url_map, &u_key).first().copied())
            .or_else(|| match title_hits.as_slice() {
                [only] => Some(*only),
                // Same title shared by several journals and no ISSN to tell them apart: keep separate.
                [_, _, ..] => None,
                [] => best_fuzzy_title_match(&merged, &rec, &t_key),
            });

        let idx = match existing_idx {
            Some(idx) => {
                merge_into(&mut merged[idx], rec);
                idx
            }
            None => {
                merged.push(rec);
                merged.len() - 1
            }
        };
        for key in [e_key, p_key] {
            if !key.is_empty() {
                issn_map.entry(key).or_insert(idx);
            }
        }
        for (map, key) in [(&mut url_map, u_key), (&mut title_map, t_key)] {
            if !key.is_empty() {
                let slots = map.entry(key).or_default();
                if !slots.contains(&idx) {
                    slots.push(idx);
                }
            }
        }
    }
    merged
}

/// Fuzzy cross-source match (title token Jaccard similarity >= 85%) for portal entries
/// lacking matching ISSN/URL metadata.
fn best_fuzzy_title_match(
    merged: &[JournalRecord],
    rec: &JournalRecord,
    t_key: &str,
) -> Option<usize> {
    if t_key.split_whitespace().count() < 2 {
        return None;
    }
    let mut best: Option<(usize, f32)> = None;
    for (i, existing) in merged.iter().enumerate() {
        if issn_conflict(existing, rec) {
            continue;
        }
        let sim = crate::parser::heuristics::jaccard_token_similarity(&existing.title, &rec.title);
        if sim >= 0.85 && best.is_none_or(|(_, b_sim)| sim > b_sim) {
            best = Some((i, sim));
        }
    }
    best.map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn journal(title: &str, issn: &str, eissn: &str) -> JournalRecord {
        JournalRecord {
            title: title.to_string(),
            issn: issn.to_string(),
            eissn: eissn.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn same_title_with_different_issn_stays_separate() {
        let mut a = journal("Jurnal Informatika", "", "2407-1730");
        let mut b = journal("Jurnal Informatika", "2086-9398", "");
        assert_eq!(deduplicate_and_merge(vec![a.clone(), b.clone()]).len(), 2);

        // A shared publisher homepage must not override the ISSN guard either.
        a.website_url = "https://ejournal.example.ac.id".to_string();
        b.website_url = "https://ejournal.example.ac.id/".to_string();
        assert_eq!(deduplicate_and_merge(vec![a, b]).len(), 2);
    }

    #[test]
    fn same_title_with_same_issn_merges_across_formats_and_fields() {
        for other in [
            journal("Jurnal Informatika", "", "2407 173x"),
            journal("Jurnal Informatika", "2407173X", ""),
        ] {
            let a = journal("Jurnal Informatika", "", "2407-173X");
            assert_eq!(deduplicate_and_merge(vec![a, other]).len(), 1);
        }
    }

    #[test]
    fn same_title_merges_when_one_side_has_no_issn() {
        let a = journal("Jurnal Informatika", "", "2407-1730");
        let b = journal("Jurnal Informatika", INFO_NOT_FOUND, "-");
        assert_eq!(deduplicate_and_merge(vec![a, b]).len(), 1);
    }

    #[test]
    fn title_shared_by_two_journals_does_not_absorb_entry_without_issn() {
        let out = deduplicate_and_merge(vec![
            journal("Jurnal Teknik Informatika", "", "2407-1730"),
            journal("Jurnal Teknik Informatika", "", "2086-9398"),
            journal("Jurnal Teknik Informatika", "", ""),
        ]);
        assert_eq!(out.len(), 3);
    }

    #[test]
    fn print_only_and_online_only_entries_join_through_record_with_both() {
        let out = deduplicate_and_merge(vec![
            journal("Jurnal Informatika", "2407-1730", ""),
            journal("Jurnal Informatika", "", "2086-9398"),
            journal("Jurnal Informatika", "2407-1730", "2086-9398"),
        ]);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn test_dedup_merge_keeps_insecure_tls_flag_with_or_semantics() {
        let secure = JournalRecord {
            title: "Jurnal Teknologi Informasi Terpadu".to_string(),
            eissn: "2502-2377".to_string(),
            source_portal: "SINTA".to_string(),
            ..Default::default()
        };
        let insecure = JournalRecord {
            title: "Jurnal Teknologi Informasi Terpadu".to_string(),
            eissn: "25022377".to_string(),
            website_url: "https://ejournal.example.ac.id/index.php/jtit".to_string(),
            source_portal: "Garuda".to_string(),
            insecure_tls: true,
            ..Default::default()
        };
        let out = deduplicate_and_merge(vec![secure.clone(), insecure.clone()]);
        assert_eq!(out.len(), 1);
        assert!(
            out[0].insecure_tls,
            "flag must survive merge (secure first)"
        );
        let out = deduplicate_and_merge(vec![insecure, secure]);
        assert_eq!(out.len(), 1);
        assert!(
            out[0].insecure_tls,
            "flag must survive merge (insecure first)"
        );
    }

    #[test]
    fn test_cross_source_dedup_merge() {
        let sinta_rec = JournalRecord {
            title: "Jurnal Sistem Informasi Bisnis".to_string(),
            sinta_score: "Sinta 3".to_string(),
            eissn: "2502-2377".to_string(),
            sinta_url: "https://sinta.kemdiktisaintek.go.id/journals/profile/123".to_string(),
            source_portal: "SINTA".to_string(),
            ..Default::default()
        };
        let garuda_rec = JournalRecord {
            title: "JSIB - Sistem Informasi Bisnis".to_string(),
            eissn: "25022377".to_string(),
            publisher: "UNDIP".to_string(),
            website_url: "https://ejournal.undip.ac.id/index.php/jsinbis".to_string(),
            garuda_url: "https://garuda.kemdiktisaintek.go.id/journal/view/456".to_string(),
            source_portal: "Garuda".to_string(),
            ..Default::default()
        };

        let out = deduplicate_and_merge(vec![sinta_rec, garuda_rec]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].sinta_score, "Sinta 3");
        assert_eq!(out[0].publisher, "UNDIP");
        assert!(out[0].website_url.contains("undip.ac.id"));
        assert!(out[0].source_portal.contains("SINTA + Garuda"));

        // Verify Paid OJS evidence always overrides DOAJ Free metadata
        let doaj_free = JournalRecord {
            title: "Jurnal Maliyah".to_string(),
            eissn: "2502-2377".to_string(),
            apc_status: "Gratis (Rp 0)".to_string(),
            publication_fee_idr: Some(0),
            apc_idr_numeric: Some(0),
            source_portal: "DOAJ".to_string(),
            ..Default::default()
        };
        let ojs_paid = JournalRecord {
            title: "Jurnal Maliyah".to_string(),
            eissn: "2502-2377".to_string(),
            apc_status: "Rp 2.220.000".to_string(),
            publication_fee: "Rp 2.220.000".to_string(),
            publication_fee_idr: Some(2_220_000),
            apc_idr_numeric: Some(2_220_000),
            source_portal: "SINTA".to_string(),
            ..Default::default()
        };
        let paid_merged = deduplicate_and_merge(vec![doaj_free, ojs_paid]);
        assert_eq!(paid_merged.len(), 1);
        assert_eq!(paid_merged[0].apc_category(), "paid");
        assert_eq!(paid_merged[0].apc_idr_numeric, Some(2_220_000));
    }

    #[test]
    fn test_fuzzy_cross_source_dedup_merge_and_turnaround_transfer() {
        let sinta = JournalRecord {
            title: "Jurnal Sistem Informasi Bisnis Indonesia".to_string(),
            sinta_score: "Sinta 2".to_string(),
            source_portal: "SINTA".to_string(),
            apc_status: "Belum diketahui".to_string(),
            ..Default::default()
        };
        let doaj_missing_issn = JournalRecord {
            title: "Jurnal Sistem Informasi dan Bisnis Indonesia".to_string(),
            source_portal: "DOAJ".to_string(),
            apc_status: "Gratis (Rp 0)".to_string(),
            apc_idr_numeric: Some(0),
            turnaround_weeks: Some(10),
            turnaround_days: Some(70),
            turnaround_label: "Sekitar 2,3 Bulan (70 Hari)".to_string(),
            citation_style: Some("APA".to_string()),
            ..Default::default()
        };
        let distinct_journal = JournalRecord {
            title: "Jurnal Keperawatan Klinis Nusantara".to_string(),
            source_portal: "DOAJ".to_string(),
            ..Default::default()
        };

        let merged = deduplicate_and_merge(vec![sinta, doaj_missing_issn, distinct_journal]);
        assert_eq!(
            merged.len(),
            2,
            "SINTA and DOAJ fuzzy title match (>=85%) should merge into 1 while keeping distinct journal"
        );
        assert_eq!(merged[0].sinta_score, "Sinta 2");
        assert!(merged[0].extra_indexes.iter().any(|x| x == "DOAJ"));
        assert_eq!(merged[0].turnaround_days, Some(70));
        assert_eq!(merged[0].turnaround_weeks, Some(10));
        assert_eq!(merged[0].citation_style.as_deref(), Some("APA"));
    }
}

#[cfg(test)]
mod fee_source_tests {
    use super::*;

    fn row(fee: i64, evidence: &str) -> JournalRecord {
        JournalRecord {
            title: "Jurnal Sumber Biaya".to_string(),
            apc_status: if fee == 0 { "Gratis (Rp 0)" } else { "Rp" }.to_string(),
            publication_fee_idr: Some(fee),
            apc_evidence: evidence.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn website_fee_beats_directory_fee_in_any_order() {
        let site = "Biaya publikasi Rp 1.000.000";
        for (site_fee, directory_fee) in [(1_000_000, 800_000), (0, 800_000), (500_000, 0)] {
            let a = row(site_fee, site);
            let b = row(directory_fee, "DOAJ APC: IDR 800000");
            for rows in [vec![a.clone(), b.clone()], vec![b, a]] {
                let merged = deduplicate_and_merge(rows);
                assert_eq!(merged.len(), 1);
                assert_eq!(merged[0].publication_fee_idr, Some(site_fee));
                assert_eq!(merged[0].apc_evidence, site);
            }
        }
    }
}
