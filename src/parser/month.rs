//! Isolated publish-month & schedule parser, filter, and issue estimator (Pantangan V3-6).

use chrono::{Datelike, Local};
use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::BTreeSet;

pub const MONTH_NAMES_ID: [&str; 12] = [
    "Januari",
    "Februari",
    "Maret",
    "April",
    "Mei",
    "Juni",
    "Juli",
    "Agustus",
    "September",
    "Oktober",
    "November",
    "Desember",
];

pub const MONTH_SHORT_ID: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
];

static RE_WORDS: Lazy<Regex> = Lazy::new(|| Regex::new(r"[A-Za-z]+").expect("valid regex"));
static RE_TOKEN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"[A-Za-z]+|\d+|[^\sA-Za-z\d]").expect("valid regex"));

const COUNT_WORD: &str =
    r"\d{1,2}|one|two|three|four|fourth|five|six|twelve|satu|dua|tiga|empat|lima|enam|dua\s+belas";

// "2 issues per year", "dua kali dalam setahun", "2 (two) times a year", "twice a year", "4 Issues pertahun"
static RE_X_PER_YEAR: Lazy<Regex> = Lazy::new(|| {
    Regex::new(&format!(
        r"(?i)\b(?:(?P<n>{COUNT_WORD})\s*(?:\([^)]{{1,12}}\)\s*)?(?:(?:kali|times?|x|issues?|edisi|editions?|nomor|numbers?|volumes?|terbitan)\b\s*)?(?:(?:terbit\w*|penerbitan|issues?)\s*)?|(?P<twice>twice)\s*|(?P<once>once|sekali)\s*)(?:(?:/\s*|(?:published|per|in|an?|each|every|one|within|dalam|selama|kurun\s+waktu|di|pada|setiap|tiap|satu|se)\s*){{1,4}}(?:years?|tahun|annum)|annually)\b"
    ))
    .expect("valid regex")
});
// "1 tahun dua kali", "setahun 2 kali"
static RE_YEAR_THEN_X: Lazy<Regex> = Lazy::new(|| {
    Regex::new(&format!(
        r"(?i)\b(?:1\s*tahun|satu\s+tahun|setahun)\s+(?P<n>{COUNT_WORD})\s*(?:\([^)]{{1,12}}\)\s*)?kali\b"
    ))
    .expect("valid regex")
});
// "every 6 months", "6 (enam) bulanan", "setiap enam bulan"
static RE_EVERY_MONTHS: Lazy<Regex> = Lazy::new(|| {
    Regex::new(&format!(
        r"(?i)\b(?:(?:every|setiap|tiap)\s*(?P<a>{COUNT_WORD})\s*(?:\([^)]{{1,12}}\)\s*)?(?:months?|bulan)|(?P<b>{COUNT_WORD})\s*(?:\([^)]{{1,12}}\)\s*)?-?(?:bulanan|monthly))\b"
    ))
    .expect("valid regex")
});
static RE_NAMED_FREQUENCY: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:(?P<f6>bi-?monthly|dwibulanan)|(?P<f4>quarterly|triwulan(?:an)?)|(?P<f3>caturwulan(?:an)?)|(?P<f2>bi-?annual(?:ly)?|semi-?\s?annual(?:ly)?|semesteran|half-yearly)|(?P<f12>monthly|bulanan|every\s+month|(?:setiap|tiap)\s+bulan)|(?P<f1>annually|tahunan|published\s+yearly|annual\s+(?:journal|publication)))\b")
        .expect("valid regex")
});

// Wording that announces a publication schedule right before or after a list of months.
static RE_SCHEDULE_CUE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:fre[kq]\w*|issues?\s*(?:per|/)|(?:per|a|each|every|in\s+one|one)\s*year|(?:per|se|satu\s+)\s*tahun|times|kali|twice|bi-?annual(?:ly)?|semi-?\s?annual(?:ly)?|quarterly|triwulan\w*|bulanan|(?:publication|publishing)\s+(?:schedule|period|months?)|(?:jadwal|periode|bulan|waktu)\s+(?:terbit\w*|penerbitan))\b")
        .expect("valid regex")
});
static RE_PUBLISH_CUE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:publish(?:ed|es)?|issued|released|appears?|di?terbit\w*|terbit)\b")
        .expect("valid regex")
});
static RE_RECURRING: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\b(?:every|each|setiap|tiap)\b").expect("valid regex"));
// Months that belong to something other than the issue schedule.
static RE_OTHER_DATE_CUE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:since|sejak|until|deadline|batas|submissions?|submit|call\s+for|penerimaan|pengiriman|conference|seminar|konferensi|workshop|pengumuman|announcements?|revisi|revisions?|accredited|terakreditasi)\b")
        .expect("valid regex")
});
static RE_ISSUE_LABEL: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:vol(?:ume)?|no|nomor|number|issue|edisi|edition|terbitan|periode?)\b")
        .expect("valid regex")
});
static RE_ISSUE_YEAR: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\b(20\d{2})\b").expect("valid regex"));

pub fn current_local_year() -> u16 {
    Local::now().year().max(2020) as u16
}

/// Extract plausible journal publication years (`2005..=max_year`) from issue/announcement headings.
pub fn extract_issue_years_from_text(text: &str, max_year: u16) -> Vec<u16> {
    RE_ISSUE_YEAR
        .captures_iter(text)
        .filter_map(|c| c[1].parse::<u16>().ok())
        .filter(|&y| (2005..=max_year).contains(&y))
        .collect()
}

/// Extract the most recent publication year across OJS issue headings or archive titles.
pub fn extract_max_issue_year(titles: &[String], max_year: u16) -> Option<u16> {
    titles
        .iter()
        .flat_map(|t| extract_issue_years_from_text(t, max_year))
        .max()
}

fn token_to_month(
    tok_original: &str,
    prev_tok: Option<&str>,
    next_tok: Option<&str>,
) -> Option<u8> {
    let low = tok_original.to_ascii_lowercase();
    match low.as_str() {
        "januari" | "january" | "jan" | "janury" | "januri" | "januasri" => Some(1),
        "februari" | "february" | "pebruari" | "feb" | "peb" => Some(2),
        "maret" | "march" | "mar" => Some(3),
        "april" | "apr" => Some(4),
        "mei" => Some(5),
        "may" => {
            // Disambiguate English modal verb "may" vs Month "May".
            let is_capitalized = tok_original.starts_with('M');
            let prev_l = prev_tok.map(str::to_ascii_lowercase).unwrap_or_default();
            let next_l = next_tok.map(str::to_ascii_lowercase).unwrap_or_default();
            let verb_following = matches!(
                next_l.as_str(),
                "be" | "have"
                    | "not"
                    | "submit"
                    | "include"
                    | "use"
                    | "apply"
                    | "also"
                    | "only"
                    | "require"
                    | "vary"
                    | "take"
                    | "publish"
                    | "appear"
            );
            if verb_following {
                return None;
            }
            let date_context = is_capitalized
                || matches!(
                    prev_l.as_str(),
                    "in" | "of" | "on" | "month" | "bulan" | "edisi" | "issue" | "and" | "dan"
                )
                || matches!(next_l.as_str(), "and" | "dan" | "to" | "hingga" | "sampai");
            if date_context {
                Some(5)
            } else {
                None
            }
        }
        "juni" | "june" | "jun" => Some(6),
        "juli" | "july" | "jul" => Some(7),
        "agustus" | "august" | "augustus" | "agu" | "agt" | "aug" => Some(8),
        "september" | "sep" | "sept" => Some(9),
        "oktober" | "october" | "okt" | "oct" => Some(10),
        "november" | "nov" | "nop" => Some(11),
        "desember" | "december" | "des" | "dec" => Some(12),
        _ => None,
    }
}

/// Extract ordered distinct publish month numbers (`1..=12`) from arbitrary text.
/// Applies a calendar-widget guard: if >= 11 distinct months appear without explicit monthly keywords,
/// treats the block as a calendar widget noise and returns empty.
pub fn extract_months_from_text(text: &str) -> Vec<u8> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let tokens: Vec<&str> = RE_WORDS.find_iter(text).map(|m| m.as_str()).collect();
    let mut found = BTreeSet::new();
    for (idx, tok) in tokens.iter().enumerate() {
        let prev = if idx > 0 { Some(tokens[idx - 1]) } else { None };
        let next = tokens.get(idx + 1).copied();
        if let Some(m) = token_to_month(tok, prev, next) {
            found.insert(m);
        }
    }

    if found.len() >= 11 {
        let low = text.to_ascii_lowercase();
        let explicit_monthly = low.contains("monthly")
            || low.contains("bulanan")
            || low.contains("every month")
            || low.contains("setiap bulan")
            || low.contains("tiap bulan")
            || low.contains("12 kali");
        if !explicit_monthly {
            return Vec::new();
        }
    }

    found.into_iter().collect()
}

pub fn month_nums_to_names_id(months: &[u8]) -> Vec<String> {
    months
        .iter()
        .filter_map(|&m| {
            if (1..=12).contains(&m) {
                Some(MONTH_NAMES_ID[(m - 1) as usize].to_string())
            } else {
                None
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
struct MonthMention {
    month: u8,
    start: usize,
    end: usize,
    /// "12 January", "July 31, 2026": a calendar date.
    has_day: bool,
    /// "January 2026": one specific issue or event.
    has_year: bool,
    /// Joined to the previous mention as a period: "January - June".
    range_from_prev: bool,
}

fn as_year(tok: &str) -> bool {
    tok.len() == 4 && (tok.starts_with("19") || tok.starts_with("20")) && tok.parse::<u16>().is_ok()
}

fn is_issue_word(tok: &str) -> bool {
    RE_ISSUE_LABEL.is_match(tok)
}

/// Group month names that form one enumeration ("March, June and September", "Issue 1: March Issue 2: September").
fn month_groups(text: &str) -> Vec<Vec<MonthMention>> {
    const MAX_GAP_TOKENS: usize = 6;
    let toks: Vec<(usize, &str)> = RE_TOKEN
        .find_iter(text)
        .map(|m| (m.start(), m.as_str()))
        .collect();
    let tok = |i: usize| toks.get(i).map(|t| t.1);
    let is_word = |t: &&str| t.starts_with(|c: char| c.is_ascii_alphabetic());

    let mut groups: Vec<Vec<MonthMention>> = Vec::new();
    // Gap tokens since the previous month while they still look like list glue.
    let mut glue: Option<Vec<&str>> = None;
    for (i, &(start, t)) in toks.iter().enumerate() {
        let prev = i.checked_sub(1).and_then(tok);
        let next = tok(i + 1);
        if let Some(month) = token_to_month(t, prev.filter(is_word), next.filter(is_word)) {
            // "No. 1 Maret" is issue number 1, not the 1st of March.
            let before_prev = match i.checked_sub(2).and_then(tok) {
                Some(".") => i.checked_sub(3).and_then(tok),
                other => other,
            };
            let is_day = |d: &str| d.parse::<u8>().is_ok_and(|d| (1..=31).contains(&d));
            let day_before = match prev {
                Some("st" | "nd" | "rd" | "th") => true,
                Some(d) => is_day(d) && !before_prev.is_some_and(is_issue_word),
                None => false,
            };
            let day_after =
                next.is_some_and(is_day) && (2..=4).any(|k| tok(i + k).is_some_and(as_year));
            let mention = MonthMention {
                month,
                start,
                end: start + t.len(),
                has_day: day_before || day_after,
                has_year: next.is_some_and(as_year),
                range_from_prev: glue.as_ref().is_some_and(|g| {
                    let mut g = g.iter().filter(|x| !as_year(x));
                    g.next().is_some_and(|x| {
                        matches!(
                            x.to_ascii_lowercase().as_str(),
                            "-" | "–" | "—" | "to" | "until" | "hingga" | "sampai"
                        )
                    }) && g.next().is_none()
                }),
            };
            match (&glue, groups.last_mut()) {
                (Some(_), Some(group)) => group.push(mention),
                _ => groups.push(vec![mention]),
            }
            glue = Some(Vec::new());
        } else if let Some(g) = glue.as_mut() {
            let low = t.to_ascii_lowercase();
            let is_glue = !is_word(&t) && !t.starts_with(|c: char| c.is_ascii_digit())
                || matches!(
                    low.as_str(),
                    "and"
                        | "dan"
                        | "serta"
                        | "amp"
                        | "or"
                        | "atau"
                        | "to"
                        | "until"
                        | "hingga"
                        | "sampai"
                        | "bulan"
                        | "every"
                        | "each"
                        | "setiap"
                        | "in"
                )
                || is_issue_word(t)
                || as_year(t)
                || (t.len() <= 2 && prev.is_some_and(is_issue_word));
            if is_glue && g.len() < MAX_GAP_TOKENS {
                g.push(t);
            } else {
                glue = None;
            }
        }
    }
    groups
}

/// Turn a group into publish months. Periods ("January-June and July-December") count once, at their
/// first month, unless the stated frequency says every named month is an issue.
fn issue_months(group: &[MonthMention], stated: Option<u8>) -> Vec<u8> {
    let all: BTreeSet<u8> = group.iter().map(|m| m.month).collect();
    let chained = group
        .windows(2)
        .any(|w| w[0].range_from_prev && w[1].range_from_prev);
    let has_range = group.iter().any(|m| m.range_from_prev);
    if has_range && stated == Some(12) && all.iter().eq([1, 12].iter()) {
        return (1..=12).collect();
    }
    // A lone "April-October" names the two issues of a journal, not one seven-month period.
    let lone_pair = group.len() == 2 && stated != Some(1);
    if !has_range || chained || lone_pair || stated == Some(all.len() as u8) {
        return all.into_iter().collect();
    }
    let starts: BTreeSet<u8> = group
        .iter()
        .filter(|m| !m.range_from_prev)
        .map(|m| m.month)
        .collect();
    starts.into_iter().collect()
}

fn count_word(raw: &str) -> Option<u8> {
    let n = match raw.to_ascii_lowercase().as_str() {
        "one" | "satu" => 1,
        "two" | "dua" => 2,
        "three" | "tiga" => 3,
        "four" | "fourth" | "empat" => 4,
        "five" | "lima" => 5,
        "six" | "enam" => 6,
        "twelve" => 12,
        other if other.starts_with("dua") => 12,
        other => other.parse().ok()?,
    };
    (1..=12).contains(&n).then_some(n)
}

/// Issues per year as stated in words: "dua kali setahun", "2 issues per year", "biannual", "6 bulanan".
pub fn stated_frequency(text: &str) -> Option<u8> {
    for cap in RE_X_PER_YEAR.captures_iter(text) {
        if cap.name("twice").is_some() {
            return Some(2);
        }
        if cap.name("once").is_some() {
            return Some(1);
        }
        if let Some(n) = cap.name("n").and_then(|n| count_word(n.as_str())) {
            return Some(n);
        }
    }
    if let Some(n) = RE_YEAR_THEN_X
        .captures(text)
        .and_then(|c| count_word(&c["n"]))
    {
        return Some(n);
    }
    if let Some(step) = RE_EVERY_MONTHS
        .captures(text)
        .and_then(|c| c.name("a").or_else(|| c.name("b")))
        .and_then(|n| count_word(n.as_str()))
        .filter(|step| 12 % step == 0)
    {
        return Some(12 / step);
    }
    let cap = RE_NAMED_FREQUENCY.captures(text)?;
    [
        ("f1", 1),
        ("f2", 2),
        ("f3", 3),
        ("f4", 4),
        ("f6", 6),
        ("f12", 12),
    ]
    .into_iter()
    .find(|(name, _)| cap.name(name).is_some())
    .map(|(_, n)| n)
}

/// Find the month list that states the publication schedule, ignoring dates and unrelated months.
fn schedule_months(text: &str, stated: Option<u8>) -> Vec<u8> {
    let mut best: Option<(u8, Vec<u8>)> = None;
    for group in month_groups(text) {
        if group.iter().any(|m| m.has_day || m.has_year) {
            continue;
        }
        let (Some(first), Some(last)) = (group.first(), group.last()) else {
            continue;
        };
        let before = &text[text.floor_char_boundary(first.start.saturating_sub(120))..first.start];
        let near = &before[before.floor_char_boundary(before.len().saturating_sub(80))..];
        let after = &text[last.end..text.ceil_char_boundary((last.end + 45).min(text.len()))];

        let after = after.split(['.', ';']).next().unwrap_or_default();

        let strong_before = RE_SCHEDULE_CUE.find_iter(before).last().map(|m| m.end());
        let strong_after = RE_SCHEDULE_CUE.is_match(after);
        // "Published: 2026-07-10" is an issue date, not a schedule.
        let publish_cue = RE_PUBLISH_CUE
            .find_iter(near)
            .filter(|m| {
                !near[m.end()..]
                    .trim_start_matches([':', ' ', '\n'])
                    .starts_with(|c: char| c.is_ascii_digit())
            })
            .last()
            .map(|m| m.end() + before.len() - near.len());
        let cue_end = strong_before.max(publish_cue);
        let other = RE_OTHER_DATE_CUE.find_iter(before).last().map(|m| m.end());
        if !strong_after && (cue_end.is_none() || other > cue_end) {
            continue;
        }

        let months = issue_months(&group, stated);
        let count = months.len() as u8;
        let strong = strong_before.is_some() || strong_after;
        let acceptable = match count {
            0 => false,
            1 => stated.is_none_or(|n| n == 1) && (strong || RE_RECURRING.is_match(near)),
            // A full calendar is a widget unless the journal really is monthly.
            11.. => stated.is_some_and(|n| n >= 11),
            _ => true,
        };
        if !acceptable {
            continue;
        }
        let score =
            u8::from(strong) * 3 + u8::from(stated == Some(count)) * 2 + u8::from(count > 1);
        if best.as_ref().is_none_or(|(b, _)| score > *b) {
            best = Some((score, months));
        }
    }
    best.map(|(_, months)| months).unwrap_or_default()
}

/// Human-readable schedule. When the known months do not add up to the stated frequency they are
/// shown as detected issues instead of being passed off as the full schedule.
pub fn schedule_label(months: &[u8], stated: Option<u8>) -> String {
    let names = month_nums_to_names_id(months);
    let joined = match names.as_slice() {
        [] => {
            return stated
                .map(|n| format!("{n} kali setahun"))
                .unwrap_or_default()
        }
        [only] => only.clone(),
        [head @ .., last] => format!("{} & {last}", head.join(", ")),
    };
    match stated {
        Some(n) if usize::from(n) != names.len() => {
            format!("{n} kali setahun (terdeteksi: {joined})")
        }
        None if names.len() == 1 => format!("Terdeteksi: {joined}"),
        _ => format!("{} kali setahun ({joined})", names.len()),
    }
}

/// Resolve both numeric months and a synchronized human-readable schedule string.
pub fn resolve_schedule_and_frequency(raw_text: &str) -> (Vec<u8>, Vec<String>, String) {
    let stated = stated_frequency(raw_text);
    let months = schedule_months(raw_text, stated);
    let names = month_nums_to_names_id(&months);
    let label = if months.is_empty() {
        schedule_label(&[], stated)
    } else {
        schedule_label(&months, Some(months.len() as u8))
    };
    (months, names, label)
}

/// Extract publish months from OJS issue/archive headings (e.g., `"Vol 4 No 2 (Juni 2025)"`).
/// Issue labels win over calendar dates such as `"Published: 3 July 2025"`.
pub fn extract_months_from_archive_titles(titles: &[String]) -> Vec<u8> {
    let mut labelled: Vec<BTreeSet<u8>> = Vec::new();
    let mut dated = BTreeSet::new();
    for (i, t) in titles.iter().take(20).enumerate() {
        // OJS repeats each heading ("Vol 1 (Maret) Vol. 1 No. 1" then "Vol 1 (Maret)").
        if i > 0 && titles[i - 1].starts_with(t.as_str()) {
            continue;
        }
        let mut months = BTreeSet::new();
        for group in month_groups(t) {
            if group.iter().any(|m| m.has_day) {
                dated.extend(group.iter().map(|m| m.month));
                continue;
            }
            let near = &t[t.floor_char_boundary(group[0].start.saturating_sub(60))..group[0].start];
            if t.len() <= 60 || RE_ISSUE_LABEL.is_match(near) {
                // One heading is one issue, so a period counts at its first month.
                months.extend(issue_months(&group, Some(1)));
            }
        }
        if !months.is_empty() {
            labelled.push(months);
        }
    }

    let all: BTreeSet<u8> = labelled.iter().flatten().copied().collect();
    let found = if labelled.is_empty() {
        dated
    } else if labelled.len() >= 6 {
        // With enough issues listed, a month seen once is a late or special issue.
        let recurring: BTreeSet<u8> = all
            .iter()
            .copied()
            .filter(|m| labelled.iter().filter(|set| set.contains(m)).count() > 1)
            .collect();
        if recurring.is_empty() {
            all
        } else {
            recurring
        }
    } else {
        all
    };
    if found.len() >= 11 {
        return Vec::new();
    }
    found.into_iter().collect()
}

/// Estimate the closest upcoming issue month relative to `current_month` (`1..=12`).
pub fn get_next_issue_estimate(months: &[u8], current_month: u8) -> String {
    if months.is_empty() {
        return "-".to_string();
    }
    let cur = current_month.clamp(1, 12);
    if months.contains(&cur) {
        let name = MONTH_NAMES_ID[(cur - 1) as usize];
        return format!("{name} (Bulan Ini)");
    }
    let next = months
        .iter()
        .copied()
        .find(|&m| m > cur)
        .unwrap_or(months[0]);
    MONTH_NAMES_ID[(next - 1) as usize].to_string()
}

pub fn get_next_issue_estimate_now(months: &[u8]) -> String {
    let cur = Local::now().month() as u8;
    get_next_issue_estimate(months, cur)
}

/// Check whether journal publish months satisfy user's selected month filter.
pub fn lolos_filter_bulan(months: &[u8], selected: &[u8], include_unknown: bool) -> bool {
    if selected.is_empty() || selected.len() >= 12 {
        return true;
    }
    if months.is_empty() {
        return include_unknown;
    }
    months.iter().any(|m| selected.contains(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn months(text: &str) -> Vec<u8> {
        resolve_schedule_and_frequency(text).0
    }

    #[test]
    fn unrelated_dates_do_not_enter_schedule() {
        for (text, expected) in [
            (
                "Published in April and October. Announcement 12 January 2026: call for papers, deadline 30 June.",
                vec![4, 10],
            ),
            (
                "Terbit bulan Januari dan Juli. Copyright notice updated 3 March 2024.",
                vec![1, 7],
            ),
            (
                "terbit 2 (dua) kali dalam setahun, yakni pada bulan Januari dan Juli telah mendapatkan nomor ISSN sejak tanggal 10 Maret 2026",
                vec![1, 7],
            ),
            (
                "terbit pertama kali bulan Januari 2022 dan diterbitkan dua kali dalam setahun yaitu pada bulan April dan Oktober",
                vec![4, 10],
            ),
            (
                "Submission opens in February and August. The journal is published biannually in June and December.",
                vec![6, 12],
            ),
            (
                "Terbit April dan Oktober. Pengumuman 12 Januari... deadline 30 Juni",
                vec![4, 10],
            ),
            (
                "Terbit April dan Oktober. Konferensi Mei dan Juni, batas revisi Januari dan Februari.",
                vec![4, 10],
            ),
            ("Jurnal terbit berkala. Pengumuman: Mei dan Juni", vec![]),
            ("The journal is published online. Revisions: March and May", vec![]),
            ("published by STIE Surakarta since December 2020", vec![]),
            ("Submission deadline: March and September", vec![]),
            ("Current Issue Vol. 2 No. 1 Published: 2026-07-10 Articles Dampak Banjir Mei dan Juni", vec![]),
        ] {
            assert_eq!(months(text), expected, "{text}");
        }
    }

    /// Wording copied from real journal pages.
    #[test]
    fn real_schedule_wording() {
        for (text, expected) in [
("2 times a year in Janury and July. Current Issue", vec![1, 7]),
("2 issues per year (June &amp; Desember)", vec![6, 12]),
            ("Frequency 3 issues per year | January, May, September DOI Prefix 10", vec![1, 5, 9]),
            ("Frequency: Biannual (March and September) Publishing Mode: Open Access", vec![3, 9]),
            ("Frekwensi Terbitan: 6 bulanan/2 Edisi Setahun (Agustus, Februari)", vec![2, 8]),
            ("regularly publishes three times (January, May, September) a year as a forum", vec![1, 5, 9]),
            ("Publication Frequency Semiannual (2 Issues/Year): Issue 1: March Issue 2: September", vec![3, 9]),
            ("Frekuensi : 4 Issues pertahun ( Maret, June, September, and December )", vec![3, 6, 9, 12]),
            ("with a frequency of 2 times a year, MAY and NOVEMBER", vec![5, 11]),
            ("Konsentrasi is published twice a year (every December and June)", vec![6, 12]),
            ("Articles will be published in January, March, May, July, September, and November", vec![1, 3, 5, 7, 9, 11]),
        ] {
            assert_eq!(months(text), expected, "{text}");
        }
    }

    #[test]
    fn periods_count_as_one_issue_each() {
        for (text, expected) in [
("published two times annually (April-October) by the Program", vec![4, 10]),
("terbit secara berkala empat kali selama setahun pada periode 1 : Januari - Maret, Periode 2 : April - Juni, Periode 3 : Juli - September, dan Periode 4 : Oktober - Desember", vec![1, 4, 7, 10]),
("published monthly, with issues released each year from January to December", (1..=12).collect()),
            (
                "terbit dua kali dalam setahun, yakni setiap Januari-Juni dan Juli-Desember",
                vec![1, 7],
            ),
            (
                "Frequency : 3 Issues Per Year (January–April, May–August, September–December)",
                vec![1, 5, 9],
            ),
            (
                "Frequency 2 issues per year |January-July DOI Prefix 10",
                vec![1, 7],
            ),
            (
                "published four times a year (March-June-September-December)",
                vec![3, 6, 9, 12],
            ),
        ] {
            assert_eq!(months(text), expected, "{text}");
        }
    }

    #[test]
    fn stated_frequency_wording() {
        for (text, expected) in [
            ("Frequency: Four-monthly", Some(3)),
            ("sebanyak tiga kali dalam kurun waktu satu tahun", Some(3)),
            ("currently publishes three a year", Some(3)),
            ("the first 2 years", None),
            ("terbit 6 (enam) bulanan", Some(2)),
            ("Terbit 4 bulanan", Some(3)),
            ("Jurnal bulanan", Some(12)),
            ("terbit enam kali dalam setahun", Some(6)),
            ("diterbitkan 1 tahun dua kali", Some(2)),
            ("published two (2) times in a year", Some(2)),
            ("published every 6 months", Some(2)),
            ("semi-annual journal", Some(2)),
            ("bimonthly journal", Some(6)),
            ("Annual Conference on Business", None),
            ("established in 2020", None),
        ] {
            assert_eq!(stated_frequency(text), expected, "{text}");
        }
    }

    #[test]
    fn archive_titles_prefer_issue_labels_over_dates() {
        let titles = |list: &[&str]| list.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        assert_eq!(
            extract_months_from_archive_titles(&titles(&[
                "Vol 4 No 2 (Desember 2025) Published: 14 January 2026",
                "Vol 4 No 1 (Juni 2025) Published: 2 July 2025",
            ])),
            vec![6, 12]
        );
        assert_eq!(
            extract_months_from_archive_titles(&titles(&[
                "Vol 14, No 2 (2026): November 2026 - April 2027"
            ])),
            vec![11]
        );
        // One special issue among regular ones is not part of the schedule.
        assert_eq!(
            extract_months_from_archive_titles(&titles(&[
                "Vol 3 No 2 (Desember 2025)",
                "Vol 3 No 1 (Juni 2025)",
                "Edisi Khusus Agustus 2024",
                "Vol 2 No 2 (Desember 2024)",
                "Vol 2 No 1 (Juni 2024)",
                "Vol 1 No 2 (Desember 2023)",
            ])),
            vec![6, 12]
        );
        // Issue numbers next to a month are not days; repeated headings count once.
        assert_eq!(
            extract_months_from_archive_titles(&titles(&[
                "Volume 1, No. 1 Maret 2019 Vol. 1 No. 1 (2019)",
                "Volume 1, No. 1 Maret 2019",
                "Volume 1, Nomor 2, September 2019 Vol. 1 No. 2 (2019)",
                "Volume 1, Nomor 2, September 2019",
                "Vol. 2 No. 1 Maret 2020",
                "Vol. 2 No. 2 September 2020",
                "Vol. 3 No. 1 Maret 2021",
                "Vol. 3 No. 2 September 2021",
                "Vol. 3 No. 3 Oktober 2021 Vol. 3 No. 3 (2021)",
                "Vol. 3 No. 3 Oktober 2021",
            ])),
            vec![3, 9]
        );
    }

    #[test]
    fn label_does_not_claim_full_schedule_from_partial_months() {
        assert_eq!(
            schedule_label(&[6, 12], Some(2)),
            "2 kali setahun (Juni & Desember)"
        );
        assert_eq!(
            schedule_label(&[8], Some(2)),
            "2 kali setahun (terdeteksi: Agustus)"
        );
        assert_eq!(schedule_label(&[8], None), "Terdeteksi: Agustus");
        assert_eq!(schedule_label(&[], Some(4)), "4 kali setahun");
        assert_eq!(schedule_label(&[], None), "");
    }

    #[test]
    fn test_month_parsing_bilingual_and_may_guard() {
        let m = extract_months_from_text(
            "Published twice a year in Mei and November. Authors may submit anytime.",
        );
        assert_eq!(m, vec![5, 11]);

        // Lowercase modal verb "may" alone should NOT produce month 5
        let verb_only =
            extract_months_from_text("Manuscripts may be submitted online throughout the year.");
        assert!(verb_only.is_empty());

        // Capitalized May + September should match
        let cap_may = extract_months_from_text("Issues appear in May and September.");
        assert_eq!(cap_may, vec![5, 9]);
    }

    #[test]
    fn test_calendar_widget_guard() {
        let calendar =
            "January February March April May June July August September October November December";
        assert!(extract_months_from_text(calendar).is_empty());

        let explicit_monthly = "This monthly journal publishes 12 kali (Januari..Desember): January February March April May June July August September October November December";
        assert_eq!(extract_months_from_text(explicit_monthly).len(), 12);
    }

    #[test]
    fn test_next_issue_and_filter() {
        assert_eq!(get_next_issue_estimate(&[3, 9], 5), "September");
        assert_eq!(get_next_issue_estimate(&[3, 9], 10), "Maret");
        assert_eq!(get_next_issue_estimate(&[5, 11], 5), "Mei (Bulan Ini)");

        assert!(lolos_filter_bulan(&[3, 9], &[9, 10], false));
        assert!(!lolos_filter_bulan(&[3, 9], &[6, 7], false));
        assert!(lolos_filter_bulan(&[], &[6, 7], true));
        assert!(!lolos_filter_bulan(&[], &[6, 7], false));
    }
}
