//! UTF-8 with BOM CSV writer for Microsoft Excel compatibility.

use crate::error::JsfsError;
use crate::models::JournalRecord;
use std::fs::File;
use std::io::Write;
use std::path::Path;

/// Neutralize spreadsheet formula injection (CWE-1236) by prefixing cells whose
/// leading non-space character is `=`, `+`, `-`, `@`, `\t`, or `\r` with `'`.
pub fn sanitize_csv_cell(field: &str) -> String {
    let after_spaces = field.trim_start_matches(' ');
    let dangerous = after_spaces.starts_with(['=', '+', '-', '@', '\t', '\r'])
        || field.trim_start().starts_with(['=', '+', '-', '@']);
    if dangerous {
        format!("'{field}")
    } else {
        field.to_string()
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
            csv_escape(&r.publish_schedule),
            csv_escape(&r.next_issue_estimate),
            csv_escape(&r.issn),
            csv_escape(&r.eissn),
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
