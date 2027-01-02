//! UTF-8 with BOM CSV writer for Microsoft Excel compatibility.

use crate::config::INFO_NOT_FOUND;
use crate::error::JsfsError;
use crate::models::JournalRecord;
use std::fs::File;
use std::io::Write;
use std::path::Path;

/// Neutralize spreadsheet formula injection (CWE-1236) by prefixing cells whose
/// leading non-space character is `=`, `+`, `-`, `@`, `\t`, or `\r` with `'`.
/// A lone `-` or a `+62` phone number needs no `'`. The number is written as `+62 ...`: Excel keeps
/// that as text, while `+6281...` becomes 6.28E+12 and `+62812-3456` is calculated as a subtraction.
fn harmless_value(field: &str) -> Option<String> {
    let value = field.trim();
    if value == "-" {
        return Some(value.to_string());
    }
    // A list of numbers such as "+62 81..., +62 81..." is safe only if every part is.
    if value.contains(',') {
        let parts: Option<Vec<String>> =
            value.split(',').map(|p| harmless_value(p.trim())).collect();
        return parts.map(|p| p.join(", "));
    }
    let number = value.strip_prefix("+62")?.trim_start();
    let is_phone = number.starts_with(|c: char| c.is_ascii_digit() || c == '(')
        && number
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, ' ' | '-' | '(' | ')' | '.'));
    is_phone.then(|| format!("+62 {number}"))
}

pub fn sanitize_csv_cell(field: &str) -> String {
    if !field.starts_with(['\t', '\r']) {
        if let Some(clean) = harmless_value(field) {
            return clean;
        }
    }
    let after_spaces = field.trim_start_matches(' ');
    let dangerous = after_spaces.starts_with(['=', '+', '-', '@', '\t', '\r'])
        || field.trim_start().starts_with(['=', '+', '-', '@']);
    if dangerous {
        format!("'{field}")
    } else {
        field.to_string()
    }
}

/// A missing ISSN is an empty cell, not the on-screen placeholder sentence.
fn issn_cell(value: &str) -> &str {
    if value.trim() == INFO_NOT_FOUND {
        ""
    } else {
        value
    }
}

fn csv_escape(field: &str) -> String {
    let safe = sanitize_csv_cell(field);
    let clean = safe.replace(['\r', '\n'], " ");
    if clean.contains(',') || clean.contains('"') || clean.contains(';') {
        format!("\"{}\"", clean.replace('"', "\"\""))
    } else {
        clean
    }
}

pub fn write_csv(path: &Path, records: &[JournalRecord]) -> Result<(), JsfsError> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let mut f = File::create(path)?;
    // UTF-8 BOM so Indonesian Excel parses UTF-8 cleanly
    f.write_all(&[0xEF, 0xBB, 0xBF])?;

    writeln!(
        f,
        "No,Nama Jurnal,Penerbit,Sumber,Peringkat SINTA,Skor Kecocokan (%),Kategori Cocok,Biaya Publikasi,Jadwal Terbit,Terbit Terdekat,ISSN,E-ISSN,Email Redaksi,Telepon/WA,Focus & Scope,Link OJS"
    )?;

    for (i, r) in records.iter().enumerate() {
        let sinta = r.accreditation_label();
        let url = if r.website_url.starts_with("http") {
            &r.website_url
        } else {
            &r.garuda_url
        };
        let row = [
            (i + 1).to_string(),
            csv_escape(&r.title),
            csv_escape(&r.publisher),
            csv_escape(&r.source_portal),
            csv_escape(&sinta),
            format!("{:.0}", r.match_score),
            csv_escape(&r.match_label),
            csv_escape(&r.apc_status),
            csv_escape(&r.schedule_text()),
            csv_escape(&r.next_issue_estimate),
            csv_escape(issn_cell(&r.issn)),
            csv_escape(issn_cell(&r.eissn)),
            csv_escape(&r.email),
            csv_escape(&r.phone),
            csv_escape(&r.focus_and_scope),
            csv_escape(url),
        ]
        .join(",");
        writeln!(f, "{row}")?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_sanitize_neutralizes_formula_prefixes() {
        for input in [
            "=1+1",
            "+cmd|' /C calc'!A0",
            "-2+3",
            "@SUM(A1:A2)",
            "\t=1+1",
            "\r=1+1",
            "  =1+1",
        ] {
            let out = sanitize_csv_cell(input);
            assert!(
                out.starts_with('\''),
                "expected leading quote for {input:?}, got {out:?}"
            );
            assert_eq!(out, format!("'{input}"));
        }
        assert_eq!(csv_escape("=1+1"), "'=1+1");
        assert_eq!(csv_escape("+cmd|' /C calc'!A0"), "'+cmd|' /C calc'!A0");
    }

    #[test]
    fn csv_sanitize_leaves_normal_text_untouched() {
        assert_eq!(
            sanitize_csv_cell("Jurnal Informatika"),
            "Jurnal Informatika"
        );
        assert_eq!(sanitize_csv_cell("Rp 500.000"), "Rp 500.000");
        assert_eq!(sanitize_csv_cell(""), "");
    }
}

#[cfg(test)]
mod clean_cell_tests {
    use super::*;

    #[test]
    fn dash_phone_and_issn_are_clean_but_formulas_stay_blocked() {
        assert_eq!(sanitize_csv_cell("-"), "-");
        assert_eq!(sanitize_csv_cell("+62 812-3456-7890"), "+62 812-3456-7890");
        assert_eq!(sanitize_csv_cell("+6281234567890"), "+62 81234567890");
        assert_eq!(sanitize_csv_cell("+62812-3456-789"), "+62 812-3456-789");
        assert_eq!(sanitize_csv_cell("+62 - 812"), "'+62 - 812");
        assert_eq!(sanitize_csv_cell("+62+cmd|'x'!A0"), "'+62+cmd|'x'!A0");
        assert_eq!(
            sanitize_csv_cell("+6281328661999, +628116706756"),
            "+62 81328661999, +62 8116706756"
        );
        assert_eq!(sanitize_csv_cell("+62 1, =cmd"), "'+62 1, =cmd");
        assert_eq!(sanitize_csv_cell("-2+3"), "'-2+3");
        assert_eq!(issn_cell(INFO_NOT_FOUND), "");
        assert_eq!(issn_cell("1234-5678"), "1234-5678");
    }
}
