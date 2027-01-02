//! Strict 3-status Article Processing Charge (APC) parser with Zero-Trap global scanning,
//! historical/OA-reader/submission-fee guards, and Regular > Fast-Track > Free priority.

use crate::config::{APC_SANITY_MAX_IDR, APC_SANITY_MIN_IDR, APC_UNKNOWN, USD_TO_IDR_RATE};
use crate::models::{
    format_apc_unified, format_idr_short, DisplayCurrency, FeeBreakdown, FeeStatus,
};
use crate::parser::focus::sanitize_html_text;
use once_cell::sync::Lazy;
use regex::Regex;
use scraper::{Html, Selector};

pub const APC_KEYWORDS: &[&str] = &[
    "apc",
    "article processing charge",
    "publication fee",
    "publication charge",
    "article publication",
    "article charge",
    "biaya publikasi",
    "biaya penerbitan",
    "biaya pemrosesan artikel",
    "biaya pengelolaan",
    "biaya artikel",
    "biaya cetak",
    "kontribusi penulis",
    "author contribution",
    "author fee",
    "submission fee",
    "submission charge",
    "no submission fee",
    "page charge",
    "free of charge",
    "no charge",
    "gratis",
    "tanpa biaya",
    "bebas biaya",
    "bebas biaya publikasi",
    "tidak dipungut biaya",
    "waived",
    "free publication",
    "author pays",
    "rupiah",
    "idr",
    "usd",
];

// Historical year statements ("from 2008 to 2018 was free of charge", "prior to 2021 free")
// must NEVER classify current journal APC as Free.
static RE_HISTORICAL_FREE_STRIP: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?is)(?:(?:from|dari|sejak|during|between)\s+(?:tahun\s+)?(?:19|20)\d{2}\s*(?:to|until|hingga|sampai|s\.?d\.?|and|-|–)\s*(?:tahun\s+)?(?:19|20)\d{2}|(?:19|20)\d{2}\s*[-–]\s*(?:19|20)\d{2}|(?:prior\s+to|before|sebelum(?:\s+tahun)?|until|hingga|sampai(?:\s+tahun)?)\s+(?:19|20)\d{2})[^.!?\n]{0,140}?(?:free(?:\s+of\s+charge)?|no\s+(?:publication\s+|apc\s+)?charges?|no\s+fees?|gratis|waived|tanpa\s+biaya|bebas\s+biaya|(?:rp\.?|idr)\s*0(?:[,.]00)?|0(?:[,.]00)?\s*\(?idr\)?)",
    )
    .expect("valid regex")
});

// Withdrawal / retraction penalty fines ("Article Withdrawal ... punished by paying US$1000", "denda penarikan naskah")
// must ALWAYS be ignored so they are never misclassified as APC.
static RE_WITHDRAWAL_PENALTY_STRIP: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?is)\b(?:article\s+withdrawal(?:\s+policy)?|withdrawal\s+(?:fee|charge|penalty|policy)|authors?\s+(?:who\s+)?withdraw\b|withdrawn|penarikan\s+(?:artikel|naskah)|denda\s+penarikan|punished\s+by\s+paying|retraction\s+(?:fee|charge|penalty))[^.!?\n;]{0,220}",
    )
    .expect("valid regex")
});

// Sentences about Open-Access free reading/downloading must NEVER trigger APC Free.
static RE_OA_READER_STRIP: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?is)[^.!?\n;]{0,140}(?:open\s+access[^.!?\n;]{0,120}(?:free|gratis|no\s+charge|readers?)|readers?\s+can\s+(?:read|download|access)[^.!?\n;]{0,140}(?:for\s+free(?:\s+of\s+charge)?|free(?:\s+of\s+charge)?|gratis|no\s+charge|without\s+charge)|(?:for\s+)?free\s+(?:of\s+charge\s+)?(?:for|to)\s+(?:read(?:ers?)?|download|access)|freely\s+available\s+to\s+(?:the\s+public|readers?|everyone)|without\s+(?:a\s+)?subscription|immediate\s+open\s+access|no\s+(?:subscription|access|reading|reader|paywall)\s+fee|membaca\s+(?:dan\s+mengunduh\s+)?(?:artikel\s+)?(?:secara\s+)?gratis|akses\s+terbuka[^.!?\n;]{0,80}gratis|journal\s+charges?\s+(?:nothing|no\s+fee)\s+to\s+read)[^.!?\n;]{0,100}",
    )
    .expect("valid regex")
});

// Strip Submission Fee / Charge = 0 so it isn't misclassified as Publication Fee = 0.
static RE_SUBMISSION_FREE_STRIP: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?is)(?:(?:article|online)\s+submission(?:\s+(?:fees?|charges?))?|submission\s+(?:fees?|charges?)|(?:biaya\s+)?(?:pengajuan|pengiriman)\s+(?:artikel|naskah)|biaya\s+(?:submit|pengiriman|pendaftaran|awal)|manuscript\s+submission(?:\s+(?:fees?|charges?))?)\s*[:=\-]?\s*(?:(?:rp\.?|idr)\s*0(?:[,.]00)?(?:\s*\(?idr\)?)?|0(?:[,.]00)?\s*(?:\(?idr\)?|\(?rp\.?\)?|\(?usd\)?|\$)?|gratis|free(?:\s+of\s+charge)?|none|tidak\s+ada)\b",
    )
    .expect("valid regex")
});

// "Penulis tidak dikenakan biaya saat mengirimkan naskah" frees the submission, not the publication.
static RE_SUBMITTING_FREE_STRIP: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)(?:tidak\s+(?:dipungut|dikenakan|menarik)\s+biaya|tanpa\s+biaya|bebas\s+biaya|gratis)(?:\s+(?:apa\s?pun|sama\s+sekali))?\s+(?:saat|ketika|pada\s+saat|untuk|dalam|pada)\s+(?:proses\s+|tahap\s+)?(?:submit|submisi|submission|mengirim\w*|pengiriman|pengajuan|mengajukan)",
    )
    .expect("valid regex")
});

// Optional hardcopy print fees (eksemplar cetak / print edition) are not online open-access APCs.
static RE_PRINT_FEE_STRIP: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?is)(?:eksemplar\s+cetak|edisi\s+cetak|versi\s+cetak|cetak\s+fisik|hardcopy(?:\s+print)?|hard\s+copy|printed\s+(?:version|copy|edition)|print\s+(?:version|edition|copy))[^.!?\n;]{0,160}?(?:(?:rp\.?|idr)\s*[\d.,]+|[\d.,]+\s*idr|\$\s*[\d.,]+|[\d.,]+\s*usd)|(?:rp\.?|idr)\s*[\d.,]+\-?\s*(?:/|per)\s*(?:eksemplar|exemplar|cop(?:y|ies))\b",
    )
    .expect("valid regex")
});

static RE_PUB_FREE_STRICT: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?is)(?:(?:article\s+publication(?:\s+online)?(?:\s+(?:fees?|charges?))?|article\s+processing\s+charges?|apc|publication\s+(?:fees?|charges?)|publishing\s+(?:fees?|charges?)|biaya\s+(?:publikasi(?:\s+online)?|penerbitan(?:\s+online)?|cetak|pengelolaan|pemrosesan\s+artikel)|kontribusi\s+penulis|page\s+charges?)\s*(?:[:=\-]|adalah|sebesar|is)?\s*(?:(?:rp\.?|idr)\s*0(?:[,.]00)?|0(?:[,.]00)?\s*(?:\(?idr\)?|\(?rp\.?\)?|\(?usd\)?|\$)?|gratis|free(?:\s+of\s+charge)?|none|tidak\s+(?:dipungut|dikenakan|ada|menarik)\s*biaya|bebas\s*biaya(?:\s+publikasi)?|tanpa\s*biaya|free\s*of\s*charge)\b|(?:free\s*of\s*charge|no\s+(?:publication\s+|apc\s+)?fees?|no\s+charge(?:\s+for\s+apc)?|does\s+not\s+charge(?:\s+any)?\s+(?:article\s+processing\s+|publication\s+|apc\s+)?(?:fee|charge)s?|tidak\s+(?:dipungut|dikenakan|menarik)\s*biaya|tanpa\s*biaya|bebas\s*biaya(?:\s+publikasi)?)\s*(?:for|to|pada|untuk)?\s*(?:publication|publishing|publish|publikasi|penerbitan|authors?|apc)?\b|(?:publication|publishing|biaya\s+publikasi(?:\s+online)?|jurnal\s+ini)\s+(?:is|adalah|bersifat|sebesar)?\s*(?:(?:rp\.?|idr)\s*0(?:[,.]00)?|0(?:[,.]00)?|free|gratis|bebas\s*biaya(?:\s+publikasi)?|tanpa\s*biaya|free\s*of\s*charge)|(?:bebas\s+biaya\s+publikasi|gratis\s+biaya\s+publikasi|tidak\s+dipungut\s+biaya\s+(?:publikasi|penerbitan)?))",
    )
    .expect("valid regex")
});

// Free-publication wordings that are only true without a condition; see `find_unconditional_free`.
static RE_FREE_VARIANT: Lazy<Regex> = Lazy::new(|| {
    Regex::new(concat!(
        r"(?i)\b(?:",
        r"(?:no|zero|without(?:\s+any)?)\s+(?:apcs?|(?:article\s+)?(?:processing|publication|publishing)\s+(?:charges?|fees?|costs?))",
        r"|(?:apcs?|(?:article\s+)?(?:processing|publication|publishing)\s+(?:charges?|fees?))\s*(?:\(apcs?\)\s*)?(?:is|are)\s+(?:(?:currently|fully|completely)\s+)?waived",
        r"|(?:offers?|provides?)\s+free\s+publication",
        r"|free\s+publication\s+for\s+all\s+(?:authors|articles|papers|submissions)",
        r")\b",
        r"|\b(?:apcs?|article\s+processing\s+charges?|publication\s+fees?)\s+(?:of|for|in)\s+this\s+journal\s+(?:is|are)\s*:?\s*\(?\s*(?:rp|idr|usd|\$)\.?\s*\)?\s*0(?:[.,]0{1,2})?(?:[^\d.,]|[.,]\D|[.,]?$)",
    ))
    .expect("valid regex")
});

static RE_EVERYONE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:for|to|from)\s+(?:all|any|every|the|both)?\s*(?:authors?|articles?|papers?|manuscripts?|submissions?)\b")
        .expect("valid regex")
});

// The waiver holds for some authors, for a while, or until a payment.
static RE_FREE_CONDITION: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:for|from|with|if|when|unless|until|before|prior|after|once|only|except|during|refund\w*|returned|payment|request|discount\w*|member\w*|partial\w*|some|certain|selected|who|whose|may|can|could|cannot|unable|jika|apabila|bila|kecuali|hanya|sampai|sebelum|selama|untuk)\b")
        .expect("valid regex")
});

/// Foreign APCs of USD 2,000 to 5,000 are common in international journals.
const FOREIGN_APC_MAX_IDR: i64 = 100_000_000;
const SUBMISSION_SANITY_MIN_IDR: i64 = 5_000;

static RE_COUNTED_NOUN: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^\s*(?:downloads?|views?|readers?|visitors?|visits?|words?|articles?|papers?|citations?|users?|unduhan|pembaca|pengunjung|kata|artikel|sitasi)\b")
        .expect("valid regex")
});

static RE_IDR_JUTA_RIBU: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)(?:rp\.?|idr)?\s*(\d+(?:[.,]\d{1,2})?)\s*(juta|jt|million|ribu|rb|k)\b")
        .expect("valid regex")
});

static RE_IDR_AMOUNT: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)(?:rp\.?|idr)\s*[:.]?\s*([\d.,]+(?:,-)?)").expect("valid regex"));

static RE_IDR_TRAILING: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)\b(\d{1,3}(?:[.,]\d{3})+(?:[.,]\d{2})?|\d{5,8}(?:[.,]\d{2})?)(?:,-)?\s*(?:\(?\s*(?:idr|rp\.?|rupiah)\s*\)?)",
    )
    .expect("valid regex")
});

// Grouped thousands ("1,500", "1.000", "1,500.00") must be tried before plain/decimal numbers ("150.00").
static RE_USD_AMOUNT: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)(?:usd|\$)\s*[:.]?\s*(\d{1,3}(?:[.,]\d{3})+(?:[.,]\d{1,2})?|\d+(?:[.,]\d{1,2})?)|\b(\d{1,3}(?:[.,]\d{3})+(?:[.,]\d{1,2})?|\d+(?:[.,]\d{1,2})?)\s*(?:\(?\s*(?:usd|dollar)\s*\)?)\b",
    )
    .expect("valid regex")
});

static RE_FOREIGN_CURRENCY: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)(€|£|¥|₹|A\$|\b(?:EUR|GBP|MYR|RM|AUD|JPY|INR)\b)\s*[:.]?\s*(\d{1,3}(?:[.,]\d{3})+(?:[.,]\d{1,2})?|\d+(?:[.,]\d{1,2})?)|\b(\d{1,3}(?:[.,]\d{3})+(?:[.,]\d{1,2})?|\d+(?:[.,]\d{1,2})?)\s*\(?\s*(EUR|GBP|MYR|AUD|JPY|INR)\s*\)?\b",
    )
    .expect("valid foreign currency regex")
});

static RE_NO_SUBMISSION_FEE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)\b(?:no|without|free|tanpa|bebas|gratis|tidak\s+ada)\s+(?:(?:article|manuscript)\s+)?(?:submission\s+(?:fees?|charges?)|biaya\s+(?:submit|submisi|submission|pengiriman|pengajuan|pendaftaran\s+(?:naskah|artikel)))\b",
    )
    .expect("valid regex")
});

// Fee labels and decoys that decide what a nearby amount pays for. The nearest label wins.
static RE_FEE_LABEL: Lazy<Regex> = Lazy::new(|| {
    Regex::new(concat!(
        r"(?i)\b(?:",
        r"(?P<submission>(?:article|manuscript|paper)\s+submission|(?:pengajuan|pengiriman)\s+(?:artikel|naskah)|submission\s+(?:fees?|charges?|costs?)|biaya\s+(?:submit|submisi|submission|pengiriman|pengajuan|pendaftaran\s+(?:naskah|artikel)))",
        r"|(?P<publication>apcs?|(?:article\s+)?(?:processing|publication|publishing|publish|production|page|author'?s?|article|open\s+access)\s+(?:fees?|charges?|costs?)|article\s+publication|(?:publikasi|penerbitan)\s+(?:artikel|naskah)|payment\s+amount|author\s+contribution|kontribusi\s+penulis|biaya\s+(?:publikasi|penerbitan|terbit|pemuatan|pemrosesan|pengelolaan|artikel|penulis|cetak))",
        r"|(?P<discount>discounts?|diskon|potongan)",
        r"|(?P<decoy>fast[\s\-]*track\s+review|ulasan\s+jalur\s+cepat|download(?:s|ed)?|unduhan|seminar|conference|konferensi|workshop|webinar|pelatihan|best\s+paper|awards?|grants?|hibah|prizes?|hadiah|penghargaan|honor(?:arium)?|subscription|langganan|membership|keanggotaan)",
        r")\b",
    ))
    .expect("valid regex")
});

// The label itself is denied: "no publication fee", "tanpa biaya publikasi". "Free" is left out because
// flattened lists read "Article Submission: Free Publication Fee: 750.000".
static RE_NEGATION_BEFORE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:no|not|without|any|tanpa|bebas|tidak\s+(?:ada|dipungut|dikenakan|menarik|memungut))\s+(?:article\s+)?$")
        .expect("valid regex")
});

static RE_FREE_CUE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:free|gratis|waived|none|no\s+(?:fees?|charges?)|tanpa\s+biaya|bebas\s+biaya|tidak\s+(?:ada|dipungut|dikenakan))\b")
        .expect("valid regex")
});

// A paid condition after a free cue: "free for review, but accepted papers pay Rp 500.000".
static RE_PAY_CONDITION: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:pay|paid|charged|accepted|acceptance|but|however|bayar|membayar|dibayar(?:kan)?|dikenakan\s+biaya|diterima|tetapi|namun)\b")
        .expect("valid regex")
});

static RE_MONEY_CUE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:fees?|charges?|charged|costs?|pay|authors?\s+pays|paid|payment|biaya|bayar|membayar|dibayar(?:kan)?|pembayaran|dikenakan|sebesar|tarif|transfer)\b")
        .expect("valid regex")
});

static RE_PUBLICATION_CUE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:publication|publish(?:ed|ing)?|publikasi|penerbitan|diterbitkan|terbit|accepted|acceptance|diterima|ready\s+to\s+issue)\b")
        .expect("valid regex")
});

static RE_SUBMISSION_CUE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:submission|submit(?:ting|ted)?|submisi|pengiriman|pengajuan)\b")
        .expect("valid regex")
});

static RE_MANUSCRIPT_CUE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)\b(?:authors?|penulis|articles?|artikel|manuscripts?|naskah|papers?|makalah)\b",
    )
    .expect("valid regex")
});

static RE_DIRECT_PUBLICATION: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:publication|publishing|publish|publikasi|penerbitan)\s*(?:[:=\-]|is|adalah|sebesar)?\s*$")
        .expect("valid regex")
});

// "Biaya Sebelumnya: Rp150.000,- Biaya Baru: Rp400.000,-": the first amount is no longer charged.
static RE_FORMER_PRICE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:sebelumnya|semula|(?:biaya|tarif|harga)\s+lama|previously|(?:previous|old|former)\s+(?:apc|fee|price|charge|rate)s?)\s*(?:adalah|sebesar|is|was)?\s*[:=]?\s*$")
        .expect("valid regex")
});

static RE_FINAL_PRICE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)=|\b(?:menjadi|becomes?|final|total|akhir|now|sekarang)\b")
        .expect("valid regex")
});

static RE_FAST_TRACK_TAG: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:fast[\s\-]*track|jalur\s+cepat|express\s*(?:review|publish|publication|track)|layanan\s+cepat|percepatan)\b")
        .expect("valid regex")
});

static RE_REGULAR_TAG: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:regular|reguler|normal\s+(?:fee|review|publish|track)|standard\s+(?:fee|publication|track))\b")
        .expect("valid regex")
});

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApcParsed {
    Free,
    Paid {
        currency: String,
        display: String,
        amount_idr: i64,
        raw_amount: String,
    },
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FeeKind {
    Publication,
    Submission,
}

#[derive(Debug, Clone)]
struct PaidCandidate {
    start: usize,
    kind: FeeKind,
    is_fast_track: bool,
    parsed: ApcParsed,
}

fn format_foreign_amount(amount: f64) -> String {
    if amount.fract().abs() < 1e-6 {
        format!("{}", amount as i64)
    } else {
        format!("{amount:.2}")
    }
}

/// Normalize Indonesian/US digit strings (e.g. `3.000.000,00`, `400.000,-`, `1.000,000`) to integer IDR.
fn parse_idr_digits(raw: &str) -> Option<i64> {
    let trimmed = raw.trim().trim_end_matches([',', '.', '-', '/']);
    if trimmed.is_empty() {
        return None;
    }

    let mut s = trimmed.to_string();
    let mut dropped_decimals = false;
    // Drop decimal cents suffix (".00", ",00", ".0") while keeping thousands groups (".000", ",000")
    if let Some(idx) = s.rfind([',', '.']) {
        let suffix = &s[idx + 1..];
        if (1..=2).contains(&suffix.len()) && suffix.chars().all(|c| c.is_ascii_digit()) {
            s = s[..idx].to_string();
            dropped_decimals = true;
        }
    }

    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    // "Rp 1.5" is not one rupiah: a tiny amount with decimals has an unclear unit, so do not guess.
    digits
        .parse::<i64>()
        .ok()
        .filter(|&v| !(dropped_decimals && (1..1_000).contains(&v)))
}

/// Parse a foreign amount where `,` and `.` may each be a thousands or a decimal separator:
/// three trailing digits mean thousands (`1,500`), one or two mean decimals (`150.00`).
fn parse_foreign_amount(raw: &str) -> Option<f64> {
    let digits = |t: &str| t.chars().filter(char::is_ascii_digit).collect::<String>();
    let normalized = match raw.rfind([',', '.']) {
        Some(i) if raw.len() - i - 1 < 3 => format!("{}.{}", digits(&raw[..i]), &raw[i + 1..]),
        _ => digits(raw),
    };
    normalized.parse::<f64>().ok().filter(|v| *v > 0.0)
}

/// The clause leading up to `pos`, at most about `max_back` bytes, cut on a character boundary.
fn clause_before(text: &str, pos: usize, max_back: usize) -> &str {
    let window = &text[text.floor_char_boundary(pos.saturating_sub(max_back))..pos];
    window
        .rfind(['.', ';', '\n'])
        .map_or(window, |i| &window[i + 1..])
}

/// Byte offset where the sentence containing `pos` starts. Dots inside numbers and in "Rp." do not count.
fn sentence_start(text: &str, pos: usize, max_back: usize) -> usize {
    let floor = text.floor_char_boundary(pos.saturating_sub(max_back));
    let window = &text[floor..pos];
    for (i, ch) in window.char_indices().rev() {
        let next = i + ch.len_utf8();
        let ends_sentence = match ch {
            ';' | '\n' | '!' | '?' => true,
            '.' => {
                window[next..].starts_with(char::is_whitespace)
                    && !window[..i].to_ascii_lowercase().ends_with("rp")
            }
            _ => false,
        };
        if ends_sentence {
            return floor + next;
        }
    }
    floor
}

/// Resolve the fee label closest to the end of `before`.
/// `None`: no label found. `Some(None)`: the label is a decoy or says the fee is free.
fn nearest_label_before(before: &str) -> Option<Option<FeeKind>> {
    let labels: Vec<_> = RE_FEE_LABEL.captures_iter(before).collect();
    for cap in labels.iter().rev() {
        let m = cap.get(0)?;
        let between = &before[m.end()..];
        if cap.name("decoy").is_some() {
            return Some(None);
        }
        if cap.name("discount").is_some() {
            let lead = before[..m.start()].trim_end().to_ascii_lowercase();
            let states_final_price = RE_FINAL_PRICE.is_match(between)
                || ["after", "setelah", "sesudah"]
                    .iter()
                    .any(|w| lead.ends_with(w));
            if states_final_price {
                continue;
            }
            return Some(None);
        }
        let kind = if cap.name("submission").is_some() {
            FeeKind::Submission
        } else {
            FeeKind::Publication
        };
        let denied = RE_NEGATION_BEFORE.is_match(&before[..m.start()])
            || RE_FREE_CUE
                .find_iter(between)
                .last()
                .is_some_and(|f| !RE_PAY_CONDITION.is_match(&between[f.end()..]));
        // "No submission fee" says nothing about what a later amount pays for.
        if denied && kind == FeeKind::Submission {
            continue;
        }
        return Some((!denied).then_some(kind));
    }
    None
}

/// Decide what the amount at `start..end` pays for, or `None` when it is not an author fee.
fn classify_fee_context(text: &str, start: usize, end: usize) -> Option<FeeKind> {
    if is_withdrawal_penalty_context(text, start, end) {
        return None;
    }
    let clause_start = sentence_start(text, start, 160);
    let before = &text[clause_start..start];
    if RE_FORMER_PRICE.is_match(before) {
        return None;
    }

    // Text after the amount, up to the next list item, amount, or sentence.
    let after_raw = &text[end..text.ceil_char_boundary((end + 60).min(text.len()))];
    let after_len = after_raw
        .char_indices()
        .find(|(_, c)| ".,;|•\n$".contains(*c) || c.is_ascii_digit())
        .map_or(after_raw.len(), |(i, _)| i);
    let after = &after_raw[..after_len];

    if let Some(resolved) = nearest_label_before(before) {
        if resolved.is_none() && RE_DIRECT_PUBLICATION.is_match(before) {
            return Some(FeeKind::Publication);
        }
        return resolved;
    }
    if let Some(cap) = RE_FEE_LABEL.captures(after) {
        if cap.name("publication").is_some() {
            return Some(FeeKind::Publication);
        }
        return cap.name("submission").map(|_| FeeKind::Submission);
    }

    // No explicit label: accept "authors pay Rp 500.000 after acceptance" style sentences.
    let clause = format!("{before} {after}");
    let has_money_cue = RE_MONEY_CUE.is_match(&clause);
    if has_money_cue || RE_DIRECT_PUBLICATION.is_match(before) {
        if RE_PUBLICATION_CUE.is_match(&clause) {
            return Some(FeeKind::Publication);
        }
        let tail = &before[before.floor_char_boundary(before.len().saturating_sub(30))..];
        if RE_SUBMISSION_CUE.is_match(tail) || RE_SUBMISSION_CUE.is_match(after) {
            return Some(FeeKind::Submission);
        }
        if RE_MANUSCRIPT_CUE.is_match(&clause) {
            return Some(FeeKind::Publication);
        }
    }

    // Price lists by author group: "All Indonesian Authors: IDR 500,000".
    if before.trim_end().ends_with(':') && RE_MANUSCRIPT_CUE.is_match(before) {
        return Some(FeeKind::Publication);
    }

    // "Article Processing Charge. Rp 500.000": the label sits in the previous sentence as a heading.
    if has_money_cue || before.trim().len() <= 15 {
        let wide = &text[text.floor_char_boundary(start.saturating_sub(200))..start];
        return match nearest_label_before(wide) {
            Some(Some(_)) if RE_PUBLICATION_CUE.is_match(wide) => Some(FeeKind::Publication),
            // "Charged only once accepted for publication. The fee is Rp 350.000"
            None if RE_PUBLICATION_CUE.is_match(wide) && !RE_FREE_CUE.is_match(wide) => {
                Some(FeeKind::Publication)
            }
            other => other.flatten(),
        };
    }
    None
}

fn is_fast_track_context(text: &str, start: usize) -> bool {
    let window = clause_before(text, start, 120);

    let last_fast = RE_FAST_TRACK_TAG
        .find_iter(window)
        .last()
        .map(|m| m.start());
    let last_reg = RE_REGULAR_TAG.find_iter(window).last().map(|m| m.start());

    match (last_fast, last_reg) {
        (Some(f), Some(r)) => f > r,
        (Some(_), None) => true,
        _ => false,
    }
}

/// Collect author-fee amounts (publication and submission) whose context names what they pay for.
fn collect_paid_candidates(scan_text: &str) -> Vec<PaidCandidate> {
    let mut candidates: Vec<PaidCandidate> = Vec::new();
    let mut push = |m: regex::Match, max_idr: i64, currency: &str, amount: String, idr: i64| {
        let end = m.start() + m.as_str().trim_end_matches(['.', ',']).len();
        let Some(kind) = classify_fee_context(scan_text, m.start(), end) else {
            return;
        };
        let is_fast_track = is_fast_track_context(scan_text, m.start());
        if is_fast_track && kind == FeeKind::Submission {
            return;
        }
        let min_idr = match kind {
            FeeKind::Publication => APC_SANITY_MIN_IDR,
            FeeKind::Submission => SUBMISSION_SANITY_MIN_IDR,
        };
        if !(min_idr..=max_idr).contains(&idr) {
            return;
        }
        let display = if currency == "IDR" {
            format_idr_short(idr)
        } else {
            format!("{currency} {amount} (~{})", format_idr_short(idr))
        };
        candidates.push(PaidCandidate {
            start: m.start(),
            kind,
            is_fast_track,
            parsed: ApcParsed::Paid {
                currency: currency.to_string(),
                display,
                amount_idr: idr,
                raw_amount: amount,
            },
        });
    };

    // 1) "Rp 1,5 juta" / "500 rb" / "750k"
    for cap in RE_IDR_JUTA_RIBU.captures_iter(scan_text) {
        let Some(m) = cap.get(0) else { continue };
        // Without "Rp"/"IDR" the number may count downloads or words, so a label must precede it.
        if m.as_str().starts_with(|c: char| c.is_ascii_digit()) {
            let before = &scan_text[sentence_start(scan_text, m.start(), 160)..m.start()];
            let counts_things = RE_COUNTED_NOUN.is_match(&scan_text[m.end()..]);
            if counts_things || nearest_label_before(before).flatten().is_none() {
                continue;
            }
        }
        let Ok(val) = cap[1].replace(',', ".").parse::<f64>() else {
            continue;
        };
        let mult = match cap[2].to_ascii_lowercase().as_str() {
            "juta" | "jt" | "million" => 1_000_000.0,
            _ => 1_000.0,
        };
        let idr = (val * mult).round() as i64;
        push(m, APC_SANITY_MAX_IDR, "IDR", idr.to_string(), idr);
    }

    // 2) "Rp. 400.000,-" / "IDR 3.000.000,00" / "Rp 1.000,000"
    // 3) Trailing currency marker: "3.000.000,00 (IDR)" / "400.000 Rupiah"
    for re in [&RE_IDR_AMOUNT, &RE_IDR_TRAILING] {
        for cap in re.captures_iter(scan_text) {
            if let (Some(m), Some(idr)) = (cap.get(0), parse_idr_digits(&cap[1])) {
                push(m, APC_SANITY_MAX_IDR, "IDR", idr.to_string(), idr);
            }
        }
    }

    // 4) USD amounts: "USD 50", "$100", "US$ 1.000"
    for cap in RE_USD_AMOUNT.captures_iter(scan_text) {
        let (Some(m), Some(num)) = (cap.get(0), cap.get(1).or_else(|| cap.get(2))) else {
            continue;
        };
        if let Some(usd) = parse_foreign_amount(num.as_str()) {
            let idr = (usd * USD_TO_IDR_RATE as f64).round() as i64;
            push(
                m,
                FOREIGN_APC_MAX_IDR,
                "USD",
                format_foreign_amount(usd),
                idr,
            );
        }
    }

    // 5) Multi-currency foreign APCs: EUR (€), GBP (£), MYR (RM), AUD (A$), JPY (¥), INR (₹)
    for cap in RE_FOREIGN_CURRENCY.captures_iter(scan_text) {
        let (Some(m), Some(num), Some(sym)) = (
            cap.get(0),
            cap.get(2).or_else(|| cap.get(3)),
            cap.get(1).or_else(|| cap.get(4)),
        ) else {
            continue;
        };
        let (code, rate_idr) = match sym.as_str().to_ascii_uppercase().as_str() {
            "EUR" | "€" => ("EUR", 17_800.0),
            "GBP" | "£" => ("GBP", 20_900.0),
            "MYR" | "RM" => ("MYR", 3_700.0),
            "AUD" | "A$" => ("AUD", 10_700.0),
            "JPY" | "¥" => ("JPY", 108.0),
            "INR" | "₹" => ("INR", 195.0),
            _ => continue,
        };
        if let Some(amount) = parse_foreign_amount(num.as_str()) {
            let idr = (amount * rate_idr).round() as i64;
            push(
                m,
                FOREIGN_APC_MAX_IDR,
                code,
                format_foreign_amount(amount),
                idr,
            );
        }
    }

    candidates.sort_by_key(|c| c.start);

    // Prefer RHS final total in same-clause tax/sum equations (e.g. "IDR 2,000,000 (+tax 11%) = IDR 2,220,000,-")
    let mut keep = vec![true; candidates.len()];
    for i in 0..candidates.len() {
        for j in (i + 1)..candidates.len() {
            let delta = candidates[j].start.saturating_sub(candidates[i].start);
            if delta > 70 {
                break;
            }
            if candidates[i].is_fast_track == candidates[j].is_fast_track
                && candidates[i].kind == candidates[j].kind
            {
                let between = &scan_text[candidates[i].start..candidates[j].start];
                if between.contains('=') && !between.contains('\n') && !between.contains(';') {
                    keep[i] = false;
                    break;
                }
            }
        }
    }
    let mut filtered = Vec::with_capacity(candidates.len());
    for (idx, c) in candidates.into_iter().enumerate() {
        if !keep[idx] {
            continue;
        }
        let amount_idr = match &c.parsed {
            ApcParsed::Paid { amount_idr, .. } => *amount_idr,
            _ => 0,
        };
        // Extreme budget bands (< Rp 50 rb or > Rp 15 jt) require Medium+ context confidence.
        if c.kind == FeeKind::Publication && !(50_000..=15_000_000).contains(&amount_idr) {
            let (conf, _) = crate::parser::heuristics::score_apc_confidence(scan_text, c.start);
            if conf == crate::models::ApcConfidence::NeedsCheck {
                continue;
            }
        }
        filtered.push(c);
    }
    filtered
}

fn is_withdrawal_penalty_context(text: &str, start: usize, end: usize) -> bool {
    let before = clause_before(text, start, 140).to_ascii_lowercase();
    let before_penalty = before.contains("withdrawal")
        || before.contains("withdrawn")
        || before.contains("penarikan naskah")
        || before.contains("penarikan artikel")
        || before.contains("denda penarikan")
        || before.contains("punished by paying")
        || before.contains("retraction fee");
    let before_pub = before.contains("publication charge")
        || before.contains("publication fee")
        || before.contains("article processing charge")
        || before.contains("biaya publikasi");
    if before_penalty && !before_pub {
        return true;
    }

    let after_end = text.ceil_char_boundary((end + 32).min(text.len()));
    let after = text[end..after_end].to_ascii_lowercase();
    after.contains("withdrawal fee")
        || after.contains("for withdrawal")
        || after.contains("retraction fee")
        || after.contains("denda penarikan")
}

/// Strip historical free statements, withdrawal penalties, Open-Access free-reader phrases,
/// and submission=0 statements before checking for free-publication cues.
pub fn sanitize_free_traps(raw_text: &str) -> String {
    let s0 = RE_WITHDRAWAL_PENALTY_STRIP.replace_all(raw_text, " ");
    let s1 = RE_HISTORICAL_FREE_STRIP.replace_all(&s0, " ");
    let s2 = RE_OA_READER_STRIP.replace_all(&s1, " ");
    let s3 = RE_SUBMISSION_FREE_STRIP.replace_all(&s2, " ");
    RE_SUBMITTING_FREE_STRIP.replace_all(&s3, " ").into_owned()
}

/// Find "no APC", "APC is waived" and similar, but only where the sentence sets no condition
/// ("waived for authors from ...") and is not about an event, an award or a download.
fn find_unconditional_free(text: &str) -> Option<(usize, usize)> {
    RE_FREE_VARIANT
        .find_iter(text)
        .find(|m| {
            let before = &text[sentence_start(text, m.start(), 90)..m.start()];
            let rest = &text[m.end()..text.ceil_char_boundary((m.end() + 90).min(text.len()))];
            let rest = rest.split(['.', ';', '\n', '!', '?']).next().unwrap_or("");
            let clause = format!("{before} {rest}");
            let clause = RE_EVERYONE.replace_all(&clause, " ");
            let decoy = RE_FEE_LABEL
                .captures_iter(&clause)
                .any(|c| c.name("decoy").is_some() || c.name("discount").is_some());
            !decoy && !RE_FREE_CONDITION.is_match(&clause)
        })
        .map(|m| (m.start(), m.end()))
}

fn extract_sentence_evidence(text: &str, focus_start: usize, focus_end: usize) -> String {
    // Callers pass `start + n` bytes as the end, which can fall inside a character.
    let focus_end = text.ceil_char_boundary(focus_end);
    let min_left = text.floor_char_boundary(focus_start.saturating_sub(95));
    let mut left = min_left;
    for (rel, ch) in text[min_left..focus_start].char_indices().rev() {
        let abs = min_left + rel;
        if ch == '\n' || ch == ';' {
            left = abs + ch.len_utf8();
            break;
        }
        if ch == '.' {
            let prev = text[min_left..abs].chars().next_back();
            let next = text[abs + 1..].chars().next();
            if next.is_some_and(char::is_whitespace)
                && prev.is_some_and(|p| !p.is_ascii_digit() && p != 'p' && p != 'P')
            {
                left = abs + 1;
                break;
            }
        }
    }

    let max_right = text.ceil_char_boundary((focus_end + 85).min(text.len()));
    let mut right = max_right;
    for (rel, ch) in text[focus_end..max_right].char_indices() {
        let abs = focus_end + rel;
        if ch == '\n' || ch == ';' {
            right = abs;
            break;
        }
        if ch == '.' {
            let next = text[abs + 1..].chars().next();
            if next.is_none() || next.is_some_and(char::is_whitespace) {
                right = abs + 1;
                break;
            }
        }
    }

    let raw_snip = text[left..right]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let trimmed = raw_snip
        .trim_start_matches(['-', '•', '*', ' ', ':', ','])
        .trim();
    if trimmed.chars().count() <= 140 {
        trimmed.to_string()
    } else {
        let cut: String = trimmed.chars().take(137).collect();
        if let Some(sp) = cut.rfind(' ') {
            format!("{}...", &cut[..sp])
        } else {
            format!("{cut}...")
        }
    }
}

/// Publication and submission fees found in one text, each judged by its own context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedFees {
    pub publication: ApcParsed,
    pub submission: ApcParsed,
}

impl From<&ApcParsed> for FeeStatus {
    fn from(fee: &ApcParsed) -> Self {
        match fee {
            ApcParsed::Unknown => Self::Unknown,
            ApcParsed::Free => Self::Free,
            ApcParsed::Paid {
                currency,
                amount_idr,
                raw_amount,
                ..
            } => Self::Paid {
                currency: currency.clone(),
                amount: raw_amount.clone(),
                idr: (*amount_idr).max(0) as u64,
            },
        }
    }
}

impl ParsedFees {
    /// Both fees as published plus their estimated total in IDR.
    pub fn breakdown(&self) -> FeeBreakdown {
        FeeBreakdown::new((&self.submission).into(), (&self.publication).into())
    }
}

pub fn parse_fees(raw_text: &str) -> ParsedFees {
    ParsedFees {
        publication: parse_apc_from_context(raw_text),
        submission: parse_submission_fee(raw_text),
    }
}

/// Submission fee only; a paid amount wins over a free statement, as for the APC.
pub fn parse_submission_fee(raw_text: &str) -> ApcParsed {
    let cleaned = RE_WITHDRAWAL_PENALTY_STRIP.replace_all(raw_text, " ");
    if let Some(paid) = collect_paid_candidates(&cleaned)
        .into_iter()
        .find(|c| c.kind == FeeKind::Submission)
    {
        return paid.parsed;
    }
    if RE_SUBMISSION_FREE_STRIP.is_match(&cleaned) || RE_NO_SUBMISSION_FEE.is_match(&cleaned) {
        return ApcParsed::Free;
    }
    ApcParsed::Unknown
}

/// Global Zero-Trap APC parser returning `(ApcParsed, evidence_snippet)`.
pub fn parse_apc_with_evidence(raw_text: &str) -> (ApcParsed, String) {
    if raw_text.trim().is_empty() {
        return (ApcParsed::Unknown, String::new());
    }

    let penalty_cleaned = RE_WITHDRAWAL_PENALTY_STRIP.replace_all(raw_text, " ");
    let print_cleaned = RE_PRINT_FEE_STRIP.replace_all(&penalty_cleaned, " ");
    let historical_cleaned = RE_HISTORICAL_FREE_STRIP.replace_all(&print_cleaned, " ");
    let mut paid_candidates = collect_paid_candidates(&historical_cleaned);
    paid_candidates.retain(|c| c.kind == FeeKind::Publication);

    if let Some(reg) = paid_candidates.iter().find(|c| !c.is_fast_track) {
        let ev = extract_sentence_evidence(
            &historical_cleaned,
            reg.start,
            (reg.start + 24).min(historical_cleaned.len()),
        );
        return (reg.parsed.clone(), ev);
    }

    let free_scan = sanitize_free_traps(&print_cleaned);
    let strict = RE_PUB_FREE_STRICT
        .find(&free_scan)
        .map(|m| (m.start(), m.end()));
    if let Some((start, end)) = strict.or_else(|| find_unconditional_free(&free_scan)) {
        let ev = extract_sentence_evidence(&free_scan, start, end);
        return (ApcParsed::Free, ev);
    }

    if let Some(ft) = paid_candidates.first() {
        let ev = extract_sentence_evidence(
            &historical_cleaned,
            ft.start,
            (ft.start + 24).min(historical_cleaned.len()),
        );
        return (ft.parsed.clone(), ev);
    }

    (ApcParsed::Unknown, String::new())
}

/// Global Zero-Trap APC parser across the full sanitized text:
/// - **Paid Always Beats Free**
/// - **Regular Fee Beats Fast Track**
/// - **Free** only when NO paid regular fee exists AND an explicit publication-free statement remains after stripping historical/OA/submission traps.
pub fn parse_apc_from_context(raw_text: &str) -> ApcParsed {
    parse_apc_with_evidence(raw_text).0
}

pub fn extract_submission_fee_idr(raw_text: &str) -> Option<u64> {
    FeeStatus::from(&parse_submission_fee(raw_text)).idr()
}

/// Inspect ALL OJS HTML fee/editorial blocks globally, returning `(ApcParsed, sub_fee, evidence)`.
pub fn extract_apc_contextual_html_with_evidence(html: &str) -> (ApcParsed, ApcParsed, String) {
    let doc = Html::parse_document(html);
    let full_text = sanitize_html_text(html);
    let sub_fee = parse_submission_fee(&full_text);

    let block_selectors = [
        "#authorFees",
        ".author_fees",
        "#submissionFees",
        "#fees",
        "table.listing",
        "div.sub_item",
        "div.pkp_block",
        "[id*='fee' i]",
        "[id*='apc' i]",
        "[class*='fee' i]",
        "[id^='custom-']",
        ".custom_block",
        "div.pkp_page_content",
    ];

    let mut combined_blocks = Vec::new();
    for sel_str in block_selectors {
        if let Ok(sel) = Selector::parse(sel_str) {
            for el in doc.select(&sel) {
                let txt = el.text().collect::<Vec<_>>().join(" ");
                let cleaned = txt.split_whitespace().collect::<Vec<_>>().join(" ");
                if cleaned.is_empty() {
                    continue;
                }
                let low = cleaned.to_ascii_lowercase();
                if APC_KEYWORDS.iter().any(|k| low.contains(k))
                    && !combined_blocks
                        .iter()
                        .any(|existing: &String| existing == &cleaned)
                {
                    combined_blocks.push(cleaned);
                }
            }
        }
    }

    let combined_text = if combined_blocks.is_empty() {
        full_text
    } else {
        format!("{}\n{}", combined_blocks.join("\n"), full_text)
    };

    let (parsed, evidence) = parse_apc_with_evidence(&combined_text);
    (parsed, sub_fee, evidence)
}

/// Inspect ALL OJS HTML fee/editorial blocks globally without stopping at the first Free cue.
pub fn extract_apc_contextual_html(html: &str) -> (ApcParsed, ApcParsed) {
    let (parsed, sub_fee, _) = extract_apc_contextual_html_with_evidence(html);
    (parsed, sub_fee)
}

pub fn apc_display_or_unknown(parsed: &ApcParsed) -> String {
    apc_display_for_currency(parsed, DisplayCurrency::Idr, USD_TO_IDR_RATE)
}

/// Format parsed APC cleanly in a single selected currency (`Idr` or `Usd`).
pub fn apc_display_for_currency(
    parsed: &ApcParsed,
    currency: DisplayCurrency,
    usd_to_idr: i64,
) -> String {
    match parsed {
        ApcParsed::Free => format_apc_unified("free", Some(0), "", currency, usd_to_idr),
        ApcParsed::Paid {
            amount_idr,
            display,
            ..
        } => {
            let numeric = (*amount_idr > 0).then_some(*amount_idr as u64);
            format_apc_unified("paid", numeric, display, currency, usd_to_idr)
        }
        ApcParsed::Unknown => APC_UNKNOWN.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paid_idr(text: &str) -> Option<(String, i64)> {
        match parse_apc_from_context(text) {
            ApcParsed::Paid {
                currency,
                amount_idr,
                ..
            } => Some((currency, amount_idr)),
            _ => None,
        }
    }

    #[test]
    fn more_free_wordings_count_only_without_a_condition() {
        for text in [
            "There are no APCs in this journal.",
            "This journal has zero APC.",
            "No article processing charges are collected.",
            "No article publication charge.",
            "The publication fee is currently waived.",
            "All article processing charges (APCs) are waived for all authors.",
            "The journal offers free publication.",
            "Penulis tidak dikenakan biaya publikasi.",
            "Publikasi artikel bebas biaya.",
            "If accepted you will be informed. The APC of this journal is (Rp) 0.00,-",
        ] {
            assert_eq!(parse_apc_from_context(text), ApcParsed::Free, "{text}");
        }
        for text in [
            "The APC is waived for authors from low-income countries.",
            "The APC can be waived upon request.",
            "The publication fee is waived until December.",
            "No APC refund is given after acceptance.",
            "Zero APC for the conference papers.",
            "The best paper award winner pays no APC.",
            "The seminar provides free publication.",
            "Free Publication Ethics",
            "The APC of this journal is Rp 0.500",
            "This journal follows the author pays model.",
            "Free download of every article, no subscription.",
            "Penulis tidak dikenakan biaya sama sekali saat mengirimkan naskah.",
            "Tanpa biaya untuk submission artikel.",
            "Informasi biaya publikasi: konfirmasi redaksi.",
            "Bagi yang membutuhkan edisi cetak, dikenakan biaya cetak Rp. 150.000,- per eksemplar.",
            "Biaya cetak jurnal Rp 100.000/eksemplar",
        ] {
            assert_eq!(parse_apc_from_context(text), ApcParsed::Unknown, "{text}");
        }
    }

    /// Wording of real fee pages that earlier searches never reached.
    #[test]
    fn real_author_fee_pages() {
        for (text, idr) in [
            ("This journal charges author fees as follows. Article Submission: 0.00 (USD) Authors are not required to pay Article Submission Fee as part of the submission process to contribute to the review costs. Article Publication Fee: Rp.300,000 IDR Due to the increasing cost of academic publication", 300_000),
            ("ARTICLE PROCESSING CHARGES (APCs) Article submission charges Free Article processing charges (APCs) IDR 300.000 Fast Track Article Processing Charges (APCs) IDR 600.000 (tentative)", 300_000),
            ("# Pengiriman Artikel: 0,00 (Rp) Penulis diharuskan membayar Biaya Pengiriman Artikel sebagai bagian dari proses pengiriman. # Ulasan Fast-Track: 0,00 (IDR) # Publikasi Artikel: 500.000,00 (Rp) Jika makalah ini diterima untuk diterbitkan, Anda akan diminta untuk membayar", 500_000),
            ("Article Processing Charges (APCs): Effective January 1, 2025, the publication fee for JTSIA is IDR 1,200,000 for Indonesian authors. The fee is waived for Indonesian authors collaborating with international co-authors.", 1_200_000),
            ("Domestic Authors (Indonesia) : IDR 800,000 International Collaboration : IDR 750,000 International Authors (all affiliations outside Indonesia) : Free Fast Track (Optional) Fee: IDR 600,000 (additional to the APC)", 800_000),
            ("Biaya Submit (Pengiriman Artikel): GRATIS Penulis tidak dikenakan biaya sama sekali saat mengirimkan naskah. Biaya Publikasi Reguler (Setelah Artikel Dinyatakan Diterima): Rp 500.000,- Layanan Fast Track (Opsional) - Rp 850.000,-", 500_000),
            ("Penyesuaian biaya publikasi berlaku untuk artikel yang submit setelah 29 Juli 2026, dengan rincian sebagai berikut: Biaya Sebelumnya: Rp150.000,- Biaya Baru: Rp400.000,-", 400_000),
            ("The author pays IDR 250.000 after the article is accepted.", 250_000),
        ] {
            match parse_apc_from_context(text) {
                ApcParsed::Paid { amount_idr, .. } => assert_eq!(amount_idr, idr, "{text}"),
                other => panic!("{other:?}: {text}"),
            }
        }
    }

    #[test]
    fn non_publication_amounts_do_not_override_free() {
        for text in [
            "Our articles reached 2 million downloads. This journal is free of charge.",
            "Our articles reached 2 million downloads, and publication is free of charge.",
            "Seminar registration fee Rp 150.000. APC: free",
            "APC: free. Seminar registration fee Rp 150.000.",
            "Best paper award Rp 500.000. No publication fee",
            "No publication fee. The best paper receives Rp 500.000.",
            "No publication fee, and reviewers receive Rp 100.000.",
            "Publication is free. The printed template costs Rp 100.000.",
            "Hadiah artikel terbaik Rp 1.000.000. Tidak dipungut biaya publikasi.",
        ] {
            assert_eq!(parse_apc_from_context(text), ApcParsed::Free, "{text}");
        }
    }

    #[test]
    fn amounts_without_fee_context_are_unknown() {
        for text in [
            "Research grant of USD 5,000 is available for lecturers.",
            "The article has 5k words and 2 million readers.",
            "Diskon Rp 100.000 untuk anggota.",
            "Total aset perusahaan Rp 500.000.000 dan laba Rp 2.000.000.",
        ] {
            assert_eq!(parse_apc_from_context(text), ApcParsed::Unknown, "{text}");
        }
    }

    #[test]
    fn thousands_and_decimal_separators() {
        for (text, currency, idr) in [
            ("APC: USD 1,500", "USD", 1_500 * 16_500),
            ("APC: EUR 1,200", "EUR", 1_200 * 17_800),
            ("APC: US$ 1.000", "USD", 1_000 * 16_500),
            ("APC: USD 1,500.00", "USD", 1_500 * 16_500),
            ("APC: USD 2,500", "USD", 2_500 * 16_500),
            ("APC: $500", "USD", 500 * 16_500),
            ("APC: USD 150.00", "USD", 150 * 16_500),
            ("APC: 1,500 USD", "USD", 1_500 * 16_500),
            ("APC: Rp 1.500.000", "IDR", 1_500_000),
            ("APC: Rp 500,000", "IDR", 500_000),
        ] {
            assert_eq!(paid_idr(text), Some((currency.to_string(), idr)), "{text}");
        }
    }

    #[test]
    fn fee_slots_keep_published_amount_and_currency() {
        let paid = |currency: &str, amount: &str, idr| FeeStatus::Paid {
            currency: currency.to_string(),
            amount: amount.to_string(),
            idr,
        };
        for (text, publication) in [
            ("APC: USD 1,500", paid("USD", "1500", 24_750_000)),
            ("APC: EUR 1,200", paid("EUR", "1200", 21_360_000)),
            ("APC: US$ 1.000", paid("USD", "1000", 16_500_000)),
            ("APC: free", FeeStatus::Free),
            ("Focus and scope", FeeStatus::Unknown),
        ] {
            assert_eq!(parse_fees(text).breakdown().publication_fee, publication);
        }
        let fees = parse_fees("Submission fee: USD 10. Publication fee: USD 100").breakdown();
        assert_eq!(fees.submission_fee, paid("USD", "10", 165_000));
        assert_eq!(fees.publication_fee, paid("USD", "100", 1_650_000));
        assert_eq!(fees.total_estimated_fee, Some(1_815_000));
    }

    #[test]
    fn submission_and_publication_fees_are_split_with_total() {
        for (text, submission, publication, total) in [
            (
                "Submission fee Rp 150.000, Publication fee Rp 500.000",
                Some(150_000),
                Some(500_000),
                Some(650_000),
            ),
            (
                "Submission fee: free. Article processing charge: Rp 350.000",
                Some(0),
                Some(350_000),
                Some(350_000),
            ),
            (
                "Biaya pendaftaran naskah Rp 100.000. Biaya publikasi: gratis.",
                Some(100_000),
                Some(0),
                Some(100_000),
            ),
            (
                "No submission fee. No publication fee.",
                Some(0),
                Some(0),
                None,
            ),
            ("Biaya submit Rp 50.000", Some(50_000), None, Some(50_000)),
        ] {
            let fees = parse_fees(text).breakdown();
            assert_eq!(fees.submission_fee.idr(), submission, "{text}");
            assert_eq!(fees.publication_fee.idr(), publication, "{text}");
            assert_eq!(fees.total_estimated_fee, total, "{text}");
        }
    }

    /// Wording copied from real OJS fee pages.
    #[test]
    fn real_ojs_fee_page_wording() {
        for (text, submission, publication) in [
            (
                "Article Submission: 0.00 (IDR) Fast-Track Review: 300.000 (IDR) Article Publication: 300.000.00 (IDR)",
                Some(0),
                Some(300_000),
            ),
            (
                "Pengiriman Artikel: 0,00 (IDR) Ulasan Jalur Cepat: 500.000 (IDR) Dengan pembayaran biaya ini, peninjauan dijamin 4 minggu. Publikasi Artikel: 350.000 (IDR) Jika makalah ini diterima",
                Some(0),
                Some(350_000),
            ),
            (
                "Biaya Penerbitan Pengajuan Naskah: 0. (IDR) Penerbitan Naskah: 300.000 (IDR)",
                Some(0),
                Some(300_000),
            ),
            (
                "Article Submission: free Publication Fee: 750.000 (IDR) Make a Submission",
                Some(0),
                Some(750_000),
            ),
            (
                "Online Submission: Free Review: Free File Download: Free Editing: Free Publish: IDR: 600.000 / Articles",
                Some(0),
                Some(600_000),
            ),
            (
                "Article Submission: Free Article Rejected: Free Article Publication: Indonesian authors: Rp 1,000,000 per accepted article",
                Some(0),
                Some(1_000_000),
            ),
            (
                "Jurnal ini tidak membebankan biaya bagi penulis untuk mengirimkan artikel [No Submission Fee]. Namun jurnal ini akan membebankan biaya kepada penulis yang artikelnya telah disetujui untuk terbit. Biaya yang dibebankan sebesar Rp 350.000 yang meliputi: 1) biaya editing",
                Some(0),
                Some(350_000),
            ),
            (
                "Submit for an initial check, however if authors are interested to publicize their papers, we charge as much as Rp. 150.000 per article.",
                None,
                Some(150_000),
            ),
            ("Colonel Sutarto 150K, Jebres, Surakarta", None, None),
            ("Total Countries 1 218.7K Total Views", None, None),
        ] {
            let fees = parse_fees(text).breakdown();
            assert_eq!(fees.submission_fee.idr(), submission, "submission: {text}");
            assert_eq!(fees.publication_fee.idr(), publication, "publication: {text}");
        }
    }

    #[test]
    fn common_fee_phrasings_are_still_detected() {
        for (text, idr) in [
            (
                "Penulis dikenakan biaya sebesar Rp 500.000 setelah artikel diterima.",
                500_000,
            ),
            ("Authors will be charged IDR 750.000 per article.", 750_000),
            (
                "Article Processing Charge. Authors must pay Rp 600.000 to the journal.",
                600_000,
            ),
            (
                "Accepted papers: Rp 300.000 for article processing charge",
                300_000,
            ),
            ("APC 500 ribu", 500_000),
            ("APC Rp 1.000.000, after discount Rp 800.000", 1_000_000),
            ("Diskon 20%, APC menjadi Rp 400.000", 400_000),
            (
                "APC is free for review, but accepted papers pay Rp 450.000",
                450_000,
            ),
        ] {
            assert_eq!(paid_idr(text).map(|p| p.1), Some(idr), "{text}");
        }
    }

    #[test]
    fn test_apc_oa_reader_and_submission_guards() {
        let oa_only = "This journal provides immediate open access to its content and readers can read articles free of charge.";
        assert_eq!(parse_apc_from_context(oa_only), ApcParsed::Unknown);

        let sub_only = "Author Fees: Article Submission: 0.00 (IDR). Authors are required to pay for fast review if needed.";
        assert_eq!(parse_apc_from_context(sub_only), ApcParsed::Unknown);
        assert_eq!(extract_submission_fee_idr(sub_only), Some(0));

        let both = "Article Submission: 0 (IDR)\nArticle Publication Fee: Rp 750.000,-";
        assert_eq!(
            parse_apc_from_context(both),
            ApcParsed::Paid {
                currency: "IDR".to_string(),
                display: "Rp 750.000".to_string(),
                amount_idr: 750_000,
                raw_amount: "750000".to_string(),
            }
        );

        let free_pub =
            "Article Processing Charge (APC): Rp 0 (Gratis / Free of charge for publication).";
        assert_eq!(parse_apc_from_context(free_pub), ApcParsed::Free);
    }

    #[test]
    fn test_apc_usd_and_juta_parsing() {
        assert_eq!(
            parse_apc_from_context("Publication Fee: USD 50"),
            ApcParsed::Paid {
                currency: "USD".to_string(),
                display: "USD 50 (~Rp 825.000)".to_string(),
                amount_idr: 825_000,
                raw_amount: "50".to_string(),
            }
        );
        assert_eq!(
            parse_apc_from_context("Biaya Publikasi: Rp 1,5 juta per artikel"),
            ApcParsed::Paid {
                currency: "IDR".to_string(),
                display: "Rp 1.500.000".to_string(),
                amount_idr: 1_500_000,
                raw_amount: "1500000".to_string(),
            }
        );
    }

    #[test]
    fn test_jsinbis_historical_free_with_decimal_apc() {
        let html = r#"
        <html><body>
        <div id="custom-0" class="pkp_page_content">
            <p>The journal from 2008 to 2018 was free of charge. Readers can read and download any full-text articles for free of charge.</p>
            <p>Starting from Volume 9, Article Publication Charge (APC): 3.000.000,00 (IDR)</p>
        </div>
        </body></html>
        "#;
        let (parsed, _) = extract_apc_contextual_html(html);
        assert_eq!(
            parsed,
            ApcParsed::Paid {
                currency: "IDR".to_string(),
                display: "Rp 3.000.000".to_string(),
                amount_idr: 3_000_000,
                raw_amount: "3000000".to_string(),
            }
        );

        // Historical + OA-reader text alone without paid APC must NOT become Free
        let trap_only = "From 2008 to 2018 was free of charge. Readers can read and download any full-text articles for free of charge.";
        assert_eq!(parse_apc_from_context(trap_only), ApcParsed::Unknown);
    }

    #[test]
    fn test_jurbisman_numbered_list_trap_with_fast_track() {
        let jurbisman_text = r#"
            Author Fees:
            1. Article Submission: 0.00 (IDR)
            2. Article Processing Charge: IDR 0 (USD 0)
            3. Fast-Track Review: 0.00 (IDR)
            4. No charge for APC during peer review.
            5. Copyediting: IDR 0
            6. Proofreading: IDR 0
            7. After the article is received and ready to issue, There is an article Publication Fee Regular Rp. 400.000,- (IDR). Fast Track Publish Fee Rp.500.000 - Rp. 750.000,-
        "#;
        assert_eq!(
            parse_apc_from_context(jurbisman_text),
            ApcParsed::Paid {
                currency: "IDR".to_string(),
                display: "Rp 400.000".to_string(),
                amount_idr: 400_000,
                raw_amount: "400000".to_string(),
            }
        );
    }

    #[test]
    fn test_unified_currency_idr_and_usd_conversion() {
        use crate::models::{reformat_ui_results_currency, JournalRecord, UiJournalItem};

        let free_parsed = ApcParsed::Free;
        assert_eq!(
            apc_display_for_currency(&free_parsed, DisplayCurrency::Idr, 16_500),
            "Gratis (Rp 0)"
        );
        assert_eq!(
            apc_display_for_currency(&free_parsed, DisplayCurrency::Usd, 16_500),
            "Free ($0)"
        );

        let paid_500k = ApcParsed::Paid {
            currency: "IDR".to_string(),
            display: "Rp 500.000".to_string(),
            amount_idr: 500_000,
            raw_amount: "500000".to_string(),
        };
        assert_eq!(
            apc_display_for_currency(&paid_500k, DisplayCurrency::Idr, 16_500),
            "Rp 500.000"
        );
        assert_eq!(
            apc_display_for_currency(&paid_500k, DisplayCurrency::Usd, 16_500),
            "$30"
        );

        // Verify round-trip IDR -> USD -> IDR preserves exact apc_idr_numeric precision
        let mut items = vec![
            UiJournalItem::from(&JournalRecord {
                title: "Jurnal Nasional Berbayar".to_string(),
                apc_status: "Rp 500.000".to_string(),
                publication_fee_idr: Some(500_000),
                apc_idr_numeric: Some(500_000),
                ..Default::default()
            }),
            UiJournalItem::from(&JournalRecord {
                title: "OpenAlex Journal".to_string(),
                apc_status: "Rp 2.475.000".to_string(),
                publication_fee_idr: Some(2_475_000),
                apc_idr_numeric: Some(2_475_000),
                ..Default::default()
            }),
            UiJournalItem::from(&JournalRecord {
                title: "Diamond OA Free".to_string(),
                apc_status: "Gratis (Rp 0)".to_string(),
                publication_fee_idr: Some(0),
                apc_idr_numeric: Some(0),
                ..Default::default()
            }),
        ];

        reformat_ui_results_currency(&mut items, DisplayCurrency::Usd, 16_500);
        assert_eq!(items[0].apc_label, "$30");
        assert_eq!(items[1].apc_label, "$150");
        assert_eq!(items[2].apc_label, "Free ($0)");
        assert_eq!(items[0].apc_idr_numeric, Some(500_000));

        reformat_ui_results_currency(&mut items, DisplayCurrency::Idr, 16_500);
        assert_eq!(items[0].apc_label, "Rp 500.000");
        assert_eq!(items[1].apc_label, "Rp 2.475.000");
        assert_eq!(items[2].apc_label, "Gratis (Rp 0)");
    }

    #[test]
    fn test_submission_fee_separation_and_multi_currency_apc() {
        let html_split = r#"
            <html><body>
            <div id="authorFees">
                <p>Article Submission: Rp 150.000 (IDR)</p>
                <p>Article Publication Fee: Rp 650.000</p>
            </div>
            </body></html>
        "#;
        let (parsed, sub_fee, _) = extract_apc_contextual_html_with_evidence(html_split);
        assert_eq!(FeeStatus::from(&sub_fee).idr(), Some(150_000));
        match parsed {
            ApcParsed::Paid { amount_idr, .. } => assert_eq!(amount_idr, 650_000),
            other => panic!("expected Paid 650_000, got {other:?}"),
        }

        match parse_apc_from_context("Article Processing Charge: EUR 100") {
            ApcParsed::Paid {
                currency,
                amount_idr,
                ..
            } => {
                assert_eq!(currency, "EUR");
                assert_eq!(amount_idr, 1_780_000);
            }
            other => panic!("expected EUR 100, got {other:?}"),
        }

        match parse_apc_from_context("Publication fee is £50 for accepted manuscripts.") {
            ApcParsed::Paid {
                currency,
                amount_idr,
                ..
            } => {
                assert_eq!(currency, "GBP");
                assert_eq!(amount_idr, 1_045_000);
            }
            other => panic!("expected GBP 50, got {other:?}"),
        }

        match parse_apc_from_context("Publication fee RM 250 per paper.") {
            ApcParsed::Paid {
                currency,
                amount_idr,
                ..
            } => {
                assert_eq!(currency, "MYR");
                assert_eq!(amount_idr, 925_000);
            }
            other => panic!("expected MYR 250, got {other:?}"),
        }

        match parse_apc_from_context("Article processing fee: A$120") {
            ApcParsed::Paid { currency, .. } => assert_eq!(currency, "AUD"),
            other => panic!("expected AUD, got {other:?}"),
        }
        match parse_apc_from_context("APC: JPY 15000") {
            ApcParsed::Paid { currency, .. } => assert_eq!(currency, "JPY"),
            other => panic!("expected JPY, got {other:?}"),
        }
        match parse_apc_from_context("Publication charge: ₹1800") {
            ApcParsed::Paid { currency, .. } => assert_eq!(currency, "INR"),
            other => panic!("expected INR, got {other:?}"),
        }
    }

    #[test]
    fn test_v48_tax_equation_submission_charge_and_withdrawal_penalty_ignored() {
        let html = r#"
            <html><body>
            <div class="pkp_page_content">
                <p>Article Submission Charge: 0.00 (IDR)</p>
                <p>Article Publication Charge: IDR 2,000,000 (+tax 11%) = IDR 2,220,000,-</p>
                <p>Article Withdrawal Policy: Authors who withdraw their manuscript after review will be punished by paying US$1000 or denda penarikan naskah Rp 1.500.000,-.</p>
            </div>
            </body></html>
        "#;
        let (parsed, sub_fee, _) = extract_apc_contextual_html_with_evidence(html);
        assert_eq!(sub_fee, ApcParsed::Free);
        match parsed {
            ApcParsed::Paid {
                currency,
                amount_idr,
                display,
                ..
            } => {
                assert_eq!(currency, "IDR");
                assert_eq!(amount_idr, 2_220_000);
                assert_eq!(display, "Rp 2.220.000");
            }
            other => panic!("expected Paid 2_220_000, got {other:?}"),
        }

        // Withdrawal penalty alone must never become APC even if > 50_000 IDR
        let penalty_only = "Article Withdrawal: Authors who withdraw their manuscript will be punished by paying US$100.";
        assert_eq!(parse_apc_from_context(penalty_only), ApcParsed::Unknown);
    }

    #[test]
    fn test_v4162_extended_apc_sanity_bands_and_pdf_text() {
        // Low-cost regional journal (Rp 35.000) with explicit APC context -> accepted
        let low_apc = "Biaya publikasi (Article Processing Charge) sebesar Rp 35.000 per naskah.";
        match parse_apc_from_context(low_apc) {
            ApcParsed::Paid { amount_idr, .. } => assert_eq!(amount_idr, 35_000),
            other => panic!("expected Paid 35_000, got {other:?}"),
        }

        // Specialized journal (Rp 20.000.000) with explicit APC context -> accepted
        let high_apc = "Article Processing Charge (APC): Rp 20.000.000,- upon acceptance.";
        match parse_apc_from_context(high_apc) {
            ApcParsed::Paid { amount_idr, .. } => assert_eq!(amount_idr, 20_000_000),
            other => panic!("expected Paid 20_000_000, got {other:?}"),
        }

        // Hardcopy/reprint negative keyword forces NeedsCheck -> rejected in < 50_000 band
        let hardcopy_low =
            "Biaya cetak hardcopy tambahan untuk penulis sebesar Rp 35.000 per eksemplar.";
        assert_eq!(parse_apc_from_context(hardcopy_low), ApcParsed::Unknown);

        // Simulated extracted text from OJS fee PDF document
        let pdf_extracted = "SURAT KEPUTUSAN PENGELOLA JURNAL\nBiaya penerbitan artikel (Publication Fee): Rp 750.000 dibayarkan setelah LoA terbit.";
        match parse_apc_from_context(pdf_extracted) {
            ApcParsed::Paid { amount_idr, .. } => assert_eq!(amount_idr, 750_000),
            other => panic!("expected Paid 750_000 from PDF text, got {other:?}"),
        }
    }

    #[test]
    fn test_v4180_ojs_submission_and_announcement_apc_phrases() {
        let free_ojs = "No submission fee. Biaya publikasi (Article Processing Charge): Free of charge untuk seluruh penulis.";
        assert_eq!(parse_apc_from_context(free_ojs), ApcParsed::Free);

        let no_charge_ojs = "This journal does not charge any article processing fee for authors.";
        assert_eq!(parse_apc_from_context(no_charge_ojs), ApcParsed::Free);

        let mixed_sub_free =
            "No submission fee. Article Processing Charge (APC): Rp 650.000 upon acceptance.";
        match parse_apc_from_context(mixed_sub_free) {
            ApcParsed::Paid { amount_idr, .. } => assert_eq!(amount_idr, 650_000),
            other => panic!("expected Paid 650_000, got {other:?}"),
        }
    }

    /// Every window around an amount is cut by byte offset, so slide a multibyte character across
    /// all of them: no panic, and the fee is still read.
    #[test]
    fn special_characters_at_any_window_edge_do_not_panic_or_change_the_fee() {
        let specials = ["“", "”", "‘", "’", "–", "—", "€", "é", "\u{fffd}", "😀"];
        for ch in specials {
            for gap in 0..230 {
                let filler = "x".repeat(gap);
                let before = format!("{ch}{filler} biaya publikasi artikel Rp 500.000 per artikel");
                assert_eq!(
                    paid_idr(&before),
                    Some(("IDR".to_string(), 500_000)),
                    "{ch:?} {gap} bytes before the label"
                );
            }
            for gap in 0..100 {
                let filler = "x".repeat(gap);
                let after = format!("Biaya publikasi artikel Rp 500.000 {filler}{ch} per artikel");
                let (parsed, evidence) = parse_apc_with_evidence(&after);
                assert!(
                    matches!(
                        parsed,
                        ApcParsed::Paid {
                            amount_idr: 500_000,
                            ..
                        }
                    ),
                    "{ch:?} {gap} bytes after the amount: {parsed:?}"
                );
                assert!(evidence.contains("Rp 500.000"), "{evidence}");
            }
        }
    }

    #[test]
    fn quoted_fee_sentences_keep_their_meaning() {
        let quotes = "“".repeat(60);
        assert_eq!(
            paid_idr(&format!(
                "{quotes}Article Publication Charge” – Rp 750.000 — ‘per article’"
            )),
            Some(("IDR".to_string(), 750_000))
        );
        // The penalty and fast-track rules must still see their cue behind the special characters.
        assert_eq!(
            paid_idr(&format!("{quotes}Denda penarikan naskah” – Rp 900.000")),
            None
        );
        assert_eq!(
            paid_idr(&format!(
                "{quotes}Fast track publication fee” – Rp 900.000. Regular publication fee – Rp 400.000"
            )),
            Some(("IDR".to_string(), 400_000))
        );
    }
}

#[cfg(test)]
mod idr_digits_tests {
    use super::parse_idr_digits;

    #[test]
    fn tiny_decimal_amount_is_not_guessed() {
        assert_eq!(parse_idr_digits("1.5"), None);
        assert_eq!(parse_idr_digits("1,50"), None);
        assert_eq!(parse_idr_digits("0.00"), Some(0));
        assert_eq!(parse_idr_digits("1.500"), Some(1_500));
        assert_eq!(parse_idr_digits("1.500.000,00"), Some(1_500_000));
        assert_eq!(parse_idr_digits("400000.00"), Some(400_000));
    }
}
