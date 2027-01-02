use once_cell::sync::OnceCell;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[cfg(feature = "plus")]
pub const APP_EDITION: &str = "JSFS+ Workstation";
#[cfg(not(feature = "plus"))]
pub const APP_EDITION: &str = "JSFS Standard";

#[cfg(feature = "plus")]
pub const IS_PLUS_EDITION: bool = true;
#[cfg(not(feature = "plus"))]
pub const IS_PLUS_EDITION: bool = false;

#[cfg(feature = "plus")]
pub const APP_VERSION: &str = "5.2.8-plus";
#[cfg(not(feature = "plus"))]
pub const APP_VERSION: &str = "4.18.8";

pub const CACHE_VERSION: &str = "4.4.0";
pub const CACHE_TTL_DAYS: i64 = 14;

#[cfg(feature = "plus")]
pub const MAX_WORKERS: usize = 64;
#[cfg(not(feature = "plus"))]
pub const MAX_WORKERS: usize = 32;

#[cfg(feature = "plus")]
pub const LOW_END_MAX_WORKERS: usize = 24;
#[cfg(not(feature = "plus"))]
pub const LOW_END_MAX_WORKERS: usize = 14;

pub const LOW_END_CPU_THRESHOLD: usize = 4;

#[cfg(feature = "plus")]
pub const SQLITE_CACHE_SIZE_KIB: i64 = 131_072; // ~128 MB workstation SQLite page cache
#[cfg(not(feature = "plus"))]
pub const SQLITE_CACHE_SIZE_KIB: i64 = 16_000;

/// Budgets from live measurement (2027-01): under half of reachable OJS home pages answered within
/// 2.6 s, about three in four within 10 s.
pub const OJS_PER_REQ_TIMEOUT_MS: u64 = 10_000;
pub const OJS_HARD_TIMEOUT_MS: u64 = 20_000;
/// Journals crawled at once on one host. Many journals share a campus server, and crawling them all
/// together made that server miss the deadline.
pub const OJS_MAX_PER_HOST: usize = 4;
pub const OLLAMA_PHASE_BUDGET_SECS: u64 = 45;
pub const OLLAMA_MAX_ITEMS: usize = 8;
pub const OLLAMA_PER_ITEM_TIMEOUT_SECS: u64 = 5;
pub const CLOUD_PER_ITEM_TIMEOUT_SECS: u64 = 8;
pub const AUTOSAVE_INTERVAL_ITEMS: usize = 50;

#[cfg(feature = "plus")]
pub const MAX_HTML_BYTES: usize = 12 * 1024 * 1024; // 12 MB
#[cfg(not(feature = "plus"))]
pub const MAX_HTML_BYTES: usize = 4 * 1024 * 1024; // 4 MB

#[cfg(feature = "plus")]
pub const MAX_TARGET_COUNT: usize = 5000;
#[cfg(not(feature = "plus"))]
pub const MAX_TARGET_COUNT: usize = 1000;
pub const DEFAULT_AI_MODEL: &str = "qwen2.5:1.5b";
pub const OLLAMA_BASE_URL: &str = "http://127.0.0.1:11434";
pub const DEFAULT_GROQ_MODEL: &str = "llama-3.1-8b-instant";
pub const DEFAULT_GEMINI_MODEL: &str = "gemini-2.5-flash";
pub const DEFAULT_OPENAI_MODEL: &str = "gpt-4o-mini";

pub const GARUDA_BASE_URL: &str = "https://garuda.kemdiktisaintek.go.id";
pub const GARUDA_JOURNAL_URL: &str = "https://garuda.kemdiktisaintek.go.id/journal";
pub const SINTA_BASE_URL: &str = "https://sinta.kemdiktisaintek.go.id";
pub const SINTA_JOURNAL_URL: &str = "https://sinta.kemdiktisaintek.go.id/journals";

pub const INFO_NOT_FOUND: &str = "Informasi tidak ditemukan dalam situs jurnal";
pub const DEAD_LINK_TEXT: &str = "Situs tidak dapat diakses";
pub const TIMEOUT_APC_LABEL: &str = "Cek Web / Timeout";
/// Fee label for journals whose site was never read because the search was stopped.
pub const NOT_CHECKED_APC_LABEL: &str = "Belum Diperiksa";
pub const RATE_LIMITED_LABEL: &str = "Perlu Cek Manual (Dibatasi Situs)";
/// Fee label for journals whose check failed unexpectedly.
pub const CHECK_FAILED_LABEL: &str = "Perlu Cek Manual";
pub const APC_UNKNOWN: &str = "Tidak dicantumkan (Cek Web)";
pub const MATCH_NO_KEYWORDS_LABEL: &str = "Tidak ada kata kunci";

pub const USD_TO_IDR_RATE: i64 = 16_500;
pub const APC_SANITY_MIN_IDR: i64 = 25_000;
pub const APC_SANITY_MAX_IDR: i64 = 25_000_000;

static RESOLVED_BASE_DIR: OnceCell<PathBuf> = OnceCell::new();
static RESOLVED_OUTPUT_DIR: OnceCell<PathBuf> = OnceCell::new();

/// Number of logical CPUs available to this process (falls back to 1).
pub fn logical_cpus() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
}

/// Deep-crawl concurrency scaled to the machine and edition.
pub fn workers_for_cpus(cpus: usize) -> usize {
    #[cfg(feature = "plus")]
    {
        (cpus.saturating_mul(4)).clamp(LOW_END_MAX_WORKERS, MAX_WORKERS)
    }
    #[cfg(not(feature = "plus"))]
    {
        if cpus <= LOW_END_CPU_THRESHOLD {
            LOW_END_MAX_WORKERS
        } else {
            MAX_WORKERS
        }
    }
}

pub fn effective_max_workers() -> usize {
    static WORKERS: OnceCell<usize> = OnceCell::new();
    *WORKERS.get_or_init(|| workers_for_cpus(logical_cpus()))
}

pub fn is_dir_writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".jsfs_write_probe_{}", std::process::id()));
    match std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Maximum size accepted when importing a backup / curation file chosen by the user.
pub const MAX_IMPORT_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Read a user-selected text file, refusing anything larger than `max_bytes` before loading it.
pub fn read_text_file_limited(path: &Path, max_bytes: u64) -> Result<String, String> {
    let len = std::fs::metadata(path)
        .map_err(|e| format!("Gagal membaca berkas: {e}"))?
        .len();
    if len > max_bytes {
        return Err(format!(
            "Berkas terlalu besar ({} MB); batas impor adalah {} MB.",
            len / (1024 * 1024),
            max_bytes / (1024 * 1024)
        ));
    }
    std::fs::read_to_string(path).map_err(|e| format!("Gagal membaca berkas: {e}"))
}

/// Read a JSON file into `T`, falling back to `T::default()` if missing or invalid.
pub fn load_json_or_default<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Ensure parent directory exists and write `value` as formatted JSON.
pub fn save_json_pretty<T: serde::Serialize + ?Sized>(
    path: &Path,
    value: &T,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(path, json)
}

fn local_appdata_jsfs_dir() -> Option<PathBuf> {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let p = PathBuf::from(local).join("JSFS");
        if !p.as_os_str().is_empty() {
            return Some(p);
        }
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        return Some(
            PathBuf::from(home)
                .join("AppData")
                .join("Local")
                .join("JSFS"),
        );
    }
    None
}

fn documents_jsfs_output_dir() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let p = PathBuf::from(home).join("Documents").join("JSFS Output");
        if !p.as_os_str().is_empty() {
            return Some(p);
        }
    }
    None
}

fn is_installed_location(dir: &Path) -> bool {
    let lower = dir
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    lower.contains("\\appdata\\local\\programs\\jsfs")
        || lower.contains("\\program files\\")
        || lower.contains("\\program files (x86)\\")
        || lower.ends_with("\\program files")
}

fn resolve_output_dir(
    exe_or_pref_dir: &Path,
    portable_base: &Path,
    docs_out: Option<PathBuf>,
    local_appdata_base: Option<PathBuf>,
) -> PathBuf {
    let local_out = local_appdata_base.map(|b| b.join("output"));
    if is_installed_location(exe_or_pref_dir) {
        if let Some(ref docs) = docs_out {
            if is_dir_writable(docs) {
                return docs.clone();
            }
        }
        if let Some(ref fb) = local_out {
            if is_dir_writable(fb) {
                return fb.clone();
            }
            return fb.clone();
        }
    }

    let portable_out = portable_base.join("output");
    if is_dir_writable(exe_or_pref_dir) && is_dir_writable(&portable_out) {
        return portable_out;
    }
    if let Some(ref docs) = docs_out {
        if is_dir_writable(docs) {
            return docs.clone();
        }
    }
    if let Some(fb) = local_out {
        if is_dir_writable(&fb) {
            return fb;
        }
        return fb;
    }
    portable_out
}

fn resolve_writable_base_dir(preferred: PathBuf, fallback: Option<PathBuf>) -> PathBuf {
    if is_dir_writable(&preferred) {
        return preferred;
    }
    if let Some(fb) = fallback {
        if is_dir_writable(&fb) {
            return fb;
        }
        return fb;
    }
    preferred
}

fn preferred_base_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let dir_str = dir.to_string_lossy();
            if !dir_str.contains("target\\debug")
                && !dir_str.contains("target/debug")
                && !dir_str.contains("target\\release")
                && !dir_str.contains("target/release")
            {
                return dir.to_path_buf();
            }
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Resolve the base directory for JSFS data (`.cache/`, `output/`, `logs/`).
///
/// Prefers the directory alongside the executable (`current_exe().parent()`) for portable usage,
/// and automatically falls back to `%LOCALAPPDATA%\JSFS` if that folder is read-only or blocked
/// by Windows Controlled Folder Access.
pub fn app_base_dir() -> PathBuf {
    RESOLVED_BASE_DIR
        .get_or_init(|| resolve_writable_base_dir(preferred_base_dir(), local_appdata_jsfs_dir()))
        .clone()
}

/// Ensure runtime directories (`.cache/`, `output/`, `logs/`) exist without panicking.
pub fn ensure_runtime_dirs() {
    for dir in [cache_dir(), output_dir(), logs_dir()] {
        let _ = std::fs::create_dir_all(dir);
    }
}

pub fn cache_dir() -> PathBuf {
    app_base_dir().join(".cache")
}

pub fn cache_db_path() -> PathBuf {
    cache_dir().join("jsfs_cache.db")
}

/// Resolve the output directory for exported reports (`.xlsx`, `.md`, `.csv`, `_LIST.txt`).
///
/// Installed builds (under `AppData\Local\Programs\JSFS` or `Program Files`) write to
/// `%USERPROFILE%\Documents\JSFS Output` (falling back to `%LOCALAPPDATA%\JSFS\output`) so users
/// can find reports easily. Portable runs use `./output` beside `jsfs.exe`, falling back to
/// `Documents\JSFS Output` if read-only.
pub fn output_dir() -> PathBuf {
    RESOLVED_OUTPUT_DIR
        .get_or_init(|| {
            let pref = preferred_base_dir();
            let base = app_base_dir();
            resolve_output_dir(
                &pref,
                &base,
                documents_jsfs_output_dir(),
                local_appdata_jsfs_dir(),
            )
        })
        .clone()
}

pub fn logs_dir() -> PathBuf {
    app_base_dir().join("logs")
}

pub fn matcher_config_path() -> PathBuf {
    cache_dir().join("matcher_config.json")
}

pub fn search_history_path() -> PathBuf {
    cache_dir().join("search_history.json")
}

pub fn app_settings_path() -> PathBuf {
    cache_dir().join("app_settings.json")
}

pub fn saved_profiles_path() -> PathBuf {
    cache_dir().join("saved_profiles.json")
}

pub fn saved_manuscripts_path() -> PathBuf {
    cache_dir().join("saved_manuscripts.json")
}

pub fn saved_shortlist_path() -> PathBuf {
    cache_dir().join("saved_shortlist.json")
}

/// Load saved shortlisted journals (`★`) from disk. A file that cannot be read in full is moved
/// aside first, because the next save would overwrite it; the journals that are still readable are
/// kept. Returns the journals and the path of that backup.
pub fn load_saved_shortlist_from(
    path: &Path,
) -> (Vec<crate::models::UiJournalItem>, Option<PathBuf>) {
    let raw = match std::fs::read(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Vec::new(), None),
        Err(e) => {
            tracing::warn!("shortlist unreadable: {e}");
            return (Vec::new(), back_up_broken_file(path));
        }
    };
    let json = raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&raw);
    if let Ok(items) = serde_json::from_slice(json) {
        return (items, None);
    }
    let readable: Vec<crate::models::UiJournalItem> =
        serde_json::from_slice::<Vec<serde_json::Value>>(json)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect();
    let backup = back_up_broken_file(path);
    if backup.is_some() && !readable.is_empty() {
        if let Err(e) = save_saved_shortlist_to(path, &readable) {
            tracing::warn!("recovered shortlist not saved: {e}");
        }
    }
    (readable, backup)
}

/// Move `path` to a new sibling `<name>.rusak-<time>.json`, never over an earlier backup.
fn back_up_broken_file(path: &Path) -> Option<PathBuf> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let backup = (0..100)
        .map(|n| path.with_extension(format!("rusak-{stamp}-{n}.json")))
        .find(|p| !p.exists())?;
    match std::fs::rename(path, &backup).or_else(|_| std::fs::copy(path, &backup).map(|_| ())) {
        Ok(()) => Some(backup),
        Err(e) => {
            tracing::warn!("broken file not backed up: {e}");
            None
        }
    }
}

pub fn load_saved_shortlist() -> (Vec<crate::models::UiJournalItem>, Option<PathBuf>) {
    load_saved_shortlist_from(&saved_shortlist_path())
}

/// Persist saved shortlisted journals (`★`) atomically.
pub fn save_saved_shortlist_to(
    path: &Path,
    items: &[crate::models::UiJournalItem],
) -> std::io::Result<()> {
    save_json_pretty_atomic(path, items)
}

pub fn save_saved_shortlist(items: &[crate::models::UiJournalItem]) -> std::io::Result<()> {
    save_saved_shortlist_to(&saved_shortlist_path(), items)
        .inspect_err(|e| tracing::warn!("shortlist not saved: {e}"))
}

/// Portable curation package (`.jsfs-list`) for sharing shortlisted candidates with advisors/team.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsfsCurationPackage {
    #[serde(default = "default_curation_format")]
    pub format: String,
    #[serde(default)]
    pub exported_at: String,
    #[serde(default)]
    pub manuscript_title: String,
    #[serde(default)]
    pub candidates: Vec<crate::models::UiJournalItem>,
}

fn default_curation_format() -> String {
    "jsfs-list-v1".to_string()
}

/// Serialize a `JsfsCurationPackage` into pretty JSON for `.jsfs-list` export.
pub fn serialize_curation_package(pkg: &JsfsCurationPackage) -> Result<String, String> {
    serde_json::to_string_pretty(pkg).map_err(|e| format!("Gagal menyusun paket kurasi: {e}"))
}

/// Parse and validate a `.jsfs-list` curation package from JSON.
pub fn deserialize_curation_package(raw: &str) -> Result<JsfsCurationPackage, String> {
    let pkg: JsfsCurationPackage = serde_json::from_str(raw)
        .map_err(|e| format!("Format berkas .jsfs-list tidak valid: {e}"))?;
    if pkg.candidates.is_empty() {
        return Err("Paket kurasi .jsfs-list tidak berisi kandidat jurnal.".to_string());
    }
    Ok(pkg)
}

fn escape_html_text(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Generate a lightweight, self-contained responsive HTML summary report for advisors (WA/Email).
pub fn generate_dospen_html_report(
    candidates: &[crate::models::UiJournalItem],
    manuscript_title: &str,
) -> String {
    let title_disp = if manuscript_title.trim().is_empty() {
        "Draf Naskah Penelitian"
    } else {
        manuscript_title.trim()
    };
    let generated_at = chrono::Local::now().format("%d %b %Y %H:%M").to_string();

    let mut rows_html = String::new();
    for (idx, j) in candidates.iter().enumerate() {
        let accred = j.accreditation_badge_text("Garuda");

        let turnaround = if let Some(days) = j.turnaround_days {
            crate::parser::heuristics::format_turnaround_estimate_id(days)
        } else if !j.turnaround_label.trim().is_empty() {
            j.turnaround_label.clone()
        } else {
            "Belum terdata".to_string()
        };

        let match_txt = if j.match_score > 0.0 {
            format!("{:.0}%", j.match_score)
        } else {
            "N/A".to_string()
        };

        let url_esc = escape_html_text(&j.url);
        let name_esc = escape_html_text(&j.nama);
        let pub_esc = escape_html_text(&j.penerbit);
        let apc_esc = escape_html_text(&j.apc_label);
        let jadwal_esc = escape_html_text(&j.jadwal_terbit);
        let turn_esc = escape_html_text(&turnaround);
        let accred_esc = escape_html_text(&accred);

        rows_html.push_str(&format!(
            "<tr>\
             <td>{}</td>\
             <td><strong>{name_esc}</strong><br><small>{pub_esc}</small><br><a href=\"{url_esc}\" target=\"_blank\" rel=\"noopener\">{url_esc}</a></td>\
             <td><span class=\"badge\">{accred_esc}</span></td>\
             <td>{match_txt}</td>\
             <td>{apc_esc}</td>\
             <td>{turn_esc}<br><small>Jadwal: {jadwal_esc}</small></td>\
             </tr>",
            idx + 1
        ));
    }

    let ms_esc = escape_html_text(title_disp);
    format!(
        "<!DOCTYPE html>\
<html lang=\"id\">\
<head>\
<meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>Ringkasan Kurasi Jurnal Dospen</title>\
<style>\
body{{font-family:system-ui,-apple-system,Segoe UI,Roboto,sans-serif;margin:0;padding:16px;background:#f6f8fb;color:#1f2937;line-height:1.45;}}\
.wrap{{max-width:960px;margin:0 auto;background:#fff;border:1px solid #e5e7eb;border-radius:10px;padding:18px;}}\
h1{{font-size:18px;margin:0 0 6px;color:#111827;}}\
.meta{{font-size:13px;color:#4b5563;margin-bottom:14px;}}\
.tbl-wrap{{overflow-x:auto;}}\
table{{width:100%;border-collapse:collapse;font-size:13px;min-width:620px;}}\
th,td{{padding:10px 8px;border-bottom:1px solid #e5e7eb;text-align:left;vertical-align:top;}}\
th{{background:#f3f4f6;font-weight:600;color:#374151;}}\
.badge{{display:inline-block;padding:2px 8px;border-radius:999px;background:#dbeafe;color:#1d4ed8;font-weight:600;font-size:12px;}}\
a{{color:#2563eb;word-break:break-all;}}\
small{{color:#6b7280;}}\
</style>\
</head>\
<body>\
<div class=\"wrap\">\
<h1>Ringkasan Kurasi Jurnal Target Publikasi</h1>\
<div class=\"meta\">Naskah: <strong>{ms_esc}</strong> | Disiapkan via JSFS pada {generated_at}</div>\
<div class=\"tbl-wrap\">\
<table>\
<thead><tr><th>No</th><th>Nama Jurnal &amp; Tautan</th><th>Akreditasi</th><th>Cocok</th><th>Estimasi APC</th><th>Estimasi &amp; Jadwal Terbit</th></tr></thead>\
<tbody>{rows_html}</tbody>\
</table>\
</div>\
</div>\
</body>\
</html>"
    )
}

/// Persisted user preference for JSFS Match Engine (`builtin` | `cloud` | `ollama`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MatcherConfig {
    pub mode: String,
    pub cloud_provider: String,
    pub cloud_api_key: String,
    pub cloud_model: String,
    pub cloud_base_url: String,
    pub ollama_model: String,
}

impl Default for MatcherConfig {
    fn default() -> Self {
        Self {
            mode: "builtin".to_string(),
            cloud_provider: "groq".to_string(),
            cloud_api_key: String::new(),
            cloud_model: DEFAULT_GROQ_MODEL.to_string(),
            cloud_base_url: "https://api.openai.com/v1".to_string(),
            ollama_model: DEFAULT_AI_MODEL.to_string(),
        }
    }
}

impl MatcherConfig {
    pub fn normalized_mode(&self) -> &str {
        match self.mode.trim().to_ascii_lowercase().as_str() {
            "cloud" => "cloud",
            "ollama" => "ollama",
            _ => "builtin",
        }
    }

    pub fn normalized_provider(&self) -> &str {
        match self.cloud_provider.trim().to_ascii_lowercase().as_str() {
            "gemini" => "gemini",
            "openai" | "openai_compatible" | "openai-compatible" => "openai_compatible",
            _ => "groq",
        }
    }

    pub fn effective_cloud_model(&self) -> String {
        let m = self.cloud_model.trim();
        if !m.is_empty() {
            return m.to_string();
        }
        default_model_for_provider(self.normalized_provider()).to_string()
    }
}

pub fn default_model_for_provider(provider: &str) -> &'static str {
    match provider {
        "gemini" => DEFAULT_GEMINI_MODEL,
        "openai" | "openai_compatible" | "openai-compatible" => DEFAULT_OPENAI_MODEL,
        _ => DEFAULT_GROQ_MODEL,
    }
}

pub fn mask_api_key(key: &str) -> String {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        return "••••••••".to_string();
    }
    let prefix: String = chars.iter().take(4).collect();
    let suffix: String = chars.iter().skip(chars.len() - 4).collect();
    format!("{prefix}••••{suffix}")
}

pub fn load_matcher_config() -> MatcherConfig {
    let mut cfg: MatcherConfig = load_json_or_default(&matcher_config_path());
    cfg.mode = cfg.normalized_mode().to_string();
    cfg.cloud_provider = cfg.normalized_provider().to_string();
    cfg
}

/// Write `value` as pretty JSON atomically: write to a sibling `.tmp` file, then rename over `path`.
pub fn save_json_pretty_atomic<T: serde::Serialize + ?Sized>(
    path: &Path,
    value: &T,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let mut tmp_name = path.as_os_str().to_owned();
    tmp_name.push(".tmp");
    let tmp = PathBuf::from(tmp_name);
    // The data must be on disk before the rename, or a power cut can leave an empty file.
    let write = || {
        let mut file = std::fs::File::create(&tmp)?;
        std::io::Write::write_all(&mut file, json.as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

pub fn save_matcher_config_to_disk(cfg: &MatcherConfig) -> std::io::Result<()> {
    save_json_pretty_atomic(&matcher_config_path(), cfg)
}

pub const MAX_SAVED_MANUSCRIPTS: usize = 5;

/// Lightweight metadata summary for switching among recently loaded manuscripts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedManuscriptEntry {
    pub file_name: String,
    pub file_path: String,
    pub word_count: usize,
    pub extracted_title: String,
    pub suggested_keywords: String,
}

/// Load saved manuscript summaries from disk, returning empty on missing/corrupt files.
pub fn load_saved_manuscripts_from(path: &Path) -> Vec<SavedManuscriptEntry> {
    let mut entries: Vec<SavedManuscriptEntry> = load_json_or_default(path);
    entries.truncate(MAX_SAVED_MANUSCRIPTS);
    entries
}

pub fn load_saved_manuscripts() -> Vec<SavedManuscriptEntry> {
    load_saved_manuscripts_from(&saved_manuscripts_path())
}

/// Persist saved manuscript summaries atomically.
pub fn save_saved_manuscripts_to(
    path: &Path,
    entries: &[SavedManuscriptEntry],
) -> std::io::Result<()> {
    let slice = &entries[..entries.len().min(MAX_SAVED_MANUSCRIPTS)];
    save_json_pretty_atomic(path, slice)
}

pub fn save_saved_manuscripts(entries: &[SavedManuscriptEntry]) -> std::io::Result<()> {
    save_saved_manuscripts_to(&saved_manuscripts_path(), entries)
}

/// Insert or move `entry` to the front, deduplicating by path and capping at `MAX_SAVED_MANUSCRIPTS`.
pub fn record_saved_manuscript(
    entries: &mut Vec<SavedManuscriptEntry>,
    entry: SavedManuscriptEntry,
) {
    if entry.file_path.trim().is_empty() {
        return;
    }
    entries.retain(|item| !item.file_path.eq_ignore_ascii_case(&entry.file_path));
    entries.insert(0, entry);
    entries.truncate(MAX_SAVED_MANUSCRIPTS);
}

/// Drop the entry of `file_path` from the collection. Returns whether there was one.
pub fn remove_saved_manuscript(entries: &mut Vec<SavedManuscriptEntry>, file_path: &str) -> bool {
    let before = entries.len();
    entries.retain(|item| !item.file_path.eq_ignore_ascii_case(file_path));
    entries.len() != before
}

/// Portable backup bundle combining all user configurations, profiles, saved manuscripts, shortlisted journals, and submission tracks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsfsBackupBundle {
    pub bundle_version: String,
    pub jsfs_version: String,
    pub exported_at: String,
    pub settings: serde_json::Value,
    pub saved_profiles: serde_json::Value,
    pub saved_manuscripts: Vec<SavedManuscriptEntry>,
    pub shortlisted_keys: Vec<String>,
    #[serde(default)]
    pub saved_shortlist: Vec<crate::models::UiJournalItem>,
    pub submission_tracks: Vec<crate::cache::SubmissionTrack>,
}

impl JsfsBackupBundle {
    pub fn new(
        settings_val: serde_json::Value,
        profiles_val: serde_json::Value,
        manuscripts: Vec<SavedManuscriptEntry>,
        shortlisted: Vec<String>,
        saved_shortlist: Vec<crate::models::UiJournalItem>,
        tracks: Vec<crate::cache::SubmissionTrack>,
    ) -> Self {
        Self {
            bundle_version: "1.0".to_string(),
            jsfs_version: APP_VERSION.to_string(),
            exported_at: chrono::Local::now().to_rfc3339(),
            settings: settings_val,
            saved_profiles: profiles_val,
            saved_manuscripts: manuscripts,
            shortlisted_keys: shortlisted,
            saved_shortlist,
            submission_tracks: tracks,
        }
    }

    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json_str(raw: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(raw)
    }
}

pub fn create_backup_bundle(
    settings_val: serde_json::Value,
    profiles_val: serde_json::Value,
    shortlisted: Vec<String>,
    saved_shortlist: Vec<crate::models::UiJournalItem>,
    tracks: Vec<crate::cache::SubmissionTrack>,
) -> JsfsBackupBundle {
    let manuscripts = load_saved_manuscripts();
    JsfsBackupBundle::new(
        settings_val,
        profiles_val,
        manuscripts,
        shortlisted,
        saved_shortlist,
        tracks,
    )
}

pub fn save_backup_bundle_to_path(bundle: &JsfsBackupBundle, dest: &Path) -> std::io::Result<()> {
    save_json_pretty(dest, bundle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_text_file_limited_rejects_oversized_file() {
        let dir = std::env::temp_dir().join(format!("jsfs-limit-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("big.json");
        std::fs::write(&f, vec![b'a'; 2048]).unwrap();
        let err = read_text_file_limited(&f, 1024).unwrap_err();
        assert!(err.contains("terlalu besar"));
        assert_eq!(read_text_file_limited(&f, 4096).unwrap().len(), 2048);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_save_json_pretty_atomic_leaves_no_tmp_file() {
        let dir = std::env::temp_dir().join(format!("jsfs-atomic-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let f = dir.join("matcher_config.json");
        save_json_pretty_atomic(&f, &MatcherConfig::default()).unwrap();
        save_json_pretty_atomic(&f, &MatcherConfig::default()).unwrap();
        assert!(f.exists());
        assert!(!dir.join("matcher_config.json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_low_end_worker_scaling() {
        assert_eq!(workers_for_cpus(1), LOW_END_MAX_WORKERS);
        assert_eq!(workers_for_cpus(4), LOW_END_MAX_WORKERS);
        #[cfg(feature = "plus")]
        {
            assert_eq!(workers_for_cpus(8), 32);
            assert_eq!(workers_for_cpus(16), MAX_WORKERS);
        }
        #[cfg(not(feature = "plus"))]
        assert_eq!(workers_for_cpus(8), MAX_WORKERS);
        assert!(effective_max_workers() >= LOW_END_MAX_WORKERS);
    }

    #[test]
    fn test_writable_base_dir_fallback() {
        let writable = std::env::temp_dir().join(format!("jsfs_cfg_ok_{}", std::process::id()));
        let fallback = std::env::temp_dir().join(format!("jsfs_cfg_fb_{}", std::process::id()));

        let chosen = resolve_writable_base_dir(writable.clone(), Some(fallback.clone()));
        assert_eq!(chosen, writable);

        let blocked_pref =
            std::env::temp_dir().join(format!("jsfs_cfg_file_{}", std::process::id()));
        std::fs::write(&blocked_pref, b"not a directory").expect("create dummy file");
        let chosen_fb = resolve_writable_base_dir(blocked_pref.clone(), Some(fallback.clone()));
        assert_eq!(chosen_fb, fallback);

        let _ = std::fs::remove_dir_all(&writable);
        let _ = std::fs::remove_dir_all(&fallback);
        let _ = std::fs::remove_file(&blocked_pref);
    }

    #[test]
    fn test_installed_and_portable_output_dir_resolution() {
        assert!(is_installed_location(Path::new(
            r"C:\Users\Student\AppData\Local\Programs\JSFS"
        )));
        assert!(is_installed_location(Path::new(r"C:\Program Files\JSFS")));
        assert!(!is_installed_location(Path::new(r"D:\PortableApps\JSFS")));

        let pid = std::process::id();
        let docs_out = std::env::temp_dir().join(format!("jsfs_docs_out_{pid}"));
        let local_fb = std::env::temp_dir().join(format!("jsfs_local_fb_{pid}"));
        let portable = std::env::temp_dir().join(format!("jsfs_port_dir_{pid}"));
        let blocked = std::env::temp_dir().join(format!("jsfs_blocked_file_{pid}"));
        std::fs::write(&blocked, b"file").expect("dummy");

        let installed_out = resolve_output_dir(
            Path::new(r"C:\Users\Student\AppData\Local\Programs\JSFS"),
            &local_fb,
            Some(docs_out.clone()),
            Some(local_fb.clone()),
        );
        assert_eq!(installed_out, docs_out);

        let port_out = resolve_output_dir(
            &portable,
            &portable,
            Some(docs_out.clone()),
            Some(local_fb.clone()),
        );
        assert_eq!(port_out, portable.join("output"));

        let ro_port_out = resolve_output_dir(
            &blocked,
            &local_fb,
            Some(docs_out.clone()),
            Some(local_fb.clone()),
        );
        assert_eq!(ro_port_out, docs_out);

        let _ = std::fs::remove_dir_all(&docs_out);
        let _ = std::fs::remove_dir_all(&local_fb);
        let _ = std::fs::remove_dir_all(&portable);
        let _ = std::fs::remove_file(&blocked);
    }

    #[test]
    fn test_saved_manuscripts_persistence() {
        let path =
            std::env::temp_dir().join(format!("jsfs_saved_ms_test_{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);

        let mut list = Vec::new();
        for i in 1..=6 {
            record_saved_manuscript(
                &mut list,
                SavedManuscriptEntry {
                    file_name: format!("paper_{i}.docx"),
                    file_path: format!(r"C:\docs\paper_{i}.docx"),
                    word_count: 3000 + i * 100,
                    extracted_title: format!("Title {i}"),
                    suggested_keywords: format!("kw{i}"),
                },
            );
        }
        assert_eq!(list.len(), MAX_SAVED_MANUSCRIPTS);
        assert_eq!(list[0].file_name, "paper_6.docx");
        assert_eq!(list[4].file_name, "paper_2.docx");

        // Re-recording an older path moves it back to the front without duplicates.
        record_saved_manuscript(
            &mut list,
            SavedManuscriptEntry {
                file_name: "paper_3.docx".to_string(),
                file_path: r"C:\docs\paper_3.docx".to_string(),
                word_count: 4200,
                extracted_title: "Updated Title 3".to_string(),
                suggested_keywords: "ai, iot".to_string(),
            },
        );
        assert_eq!(list.len(), MAX_SAVED_MANUSCRIPTS);
        assert_eq!(list[0].file_name, "paper_3.docx");
        assert_eq!(list[0].word_count, 4200);

        save_saved_manuscripts_to(&path, &list).expect("save manuscripts");
        let reloaded = load_saved_manuscripts_from(&path);
        assert_eq!(reloaded, list);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn test_backup_bundle_serialization_roundtrip() {
        let bundle = JsfsBackupBundle::new(
            serde_json::json!({ "theme": "dark", "polite": true }),
            serde_json::json!([{ "name": "Skripsi AI" }]),
            vec![SavedManuscriptEntry {
                file_name: "skripsi.docx".to_string(),
                file_path: "C:\\skripsi.docx".to_string(),
                word_count: 5500,
                extracted_title: "Analisis Sentimen".to_string(),
                suggested_keywords: "nlp, svm".to_string(),
            }],
            vec!["https://ojs.example.ac.id/journal".to_string()],
            vec![crate::models::UiJournalItem {
                nama: "Jurnal Teknologi Informasi".to_string(),
                url: "https://ojs.example.ac.id/journal".to_string(),
                sinta: "2".to_string(),
                ..Default::default()
            }],
            vec![crate::cache::SubmissionTrack {
                journal_key: "https://ojs.example.ac.id/journal".to_string(),
                status: "Submitted".to_string(),
                submitted_date: "2026-11-17".to_string(),
                notes: "Menunggu reviewer".to_string(),
                updated_at: "2026-11-17T08:00:00Z".to_string(),
            }],
        );

        let json = bundle.to_json_pretty().expect("serialize backup bundle");
        assert!(json.contains("bundle_version"));
        assert!(json.contains("skripsi.docx"));
        assert!(json.contains("Jurnal Teknologi Informasi"));
        assert!(json.contains("Menunggu reviewer"));

        let restored = JsfsBackupBundle::from_json_str(&json).expect("deserialize backup bundle");
        assert_eq!(restored.bundle_version, "1.0");
        assert_eq!(restored.saved_manuscripts.len(), 1);
        assert_eq!(restored.shortlisted_keys.len(), 1);
        assert_eq!(restored.saved_shortlist.len(), 1);
        assert_eq!(restored.saved_shortlist[0].sinta, "2");
        assert_eq!(restored.submission_tracks.len(), 1);
        assert_eq!(restored.submission_tracks[0].status, "Submitted");
    }

    #[test]
    fn test_saved_shortlist_persistence() {
        let dir = std::env::temp_dir().join(format!("jsfs_shortlist_test_{}", std::process::id()));
        let path = dir.join("saved_shortlist.json");
        let _ = std::fs::remove_dir_all(&dir);

        let items = vec![
            crate::models::UiJournalItem {
                nama: "Jurnal Rekayasa Sistem".to_string(),
                penerbit: "Universitas Negeri".to_string(),
                url: "https://jrs.example.ac.id".to_string(),
                sinta: "2".to_string(),
                apc_label: "Rp 0".to_string(),
                ..Default::default()
            },
            crate::models::UiJournalItem {
                nama: "Jurnal Sains Komputer".to_string(),
                penerbit: "Institut Teknologi".to_string(),
                url: "https://jsk.example.ac.id".to_string(),
                sinta: "3".to_string(),
                apc_label: "Rp 500.000".to_string(),
                ..Default::default()
            },
        ];

        save_saved_shortlist_to(&path, &items).expect("save shortlist");
        let (loaded, backup) = load_saved_shortlist_from(&path);
        assert!(backup.is_none());
        assert!(!dir.join("saved_shortlist.json.tmp").exists());
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].nama, "Jurnal Rekayasa Sistem");
        assert_eq!(loaded[0].sinta, "2");
        assert_eq!(loaded[1].nama, "Jurnal Sains Komputer");
        assert_eq!(loaded[1].apc_label, "Rp 500.000");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_curation_package_roundtrip_and_dospen_html() {
        let items = vec![crate::models::UiJournalItem {
            nama: "Jurnal Teknologi & Informasi <Uji>".to_string(),
            penerbit: "Universitas Nusantara".to_string(),
            url: "https://jti.example.ac.id".to_string(),
            sinta: "2".to_string(),
            match_score: 86.5,
            apc_label: "Gratis (Rp 0)".to_string(),
            jadwal_terbit: "Mei & November".to_string(),
            turnaround_days: Some(75),
            ..Default::default()
        }];
        let pkg = JsfsCurationPackage {
            format: "jsfs-list-v1".to_string(),
            exported_at: "2026-11-25 20:00".to_string(),
            manuscript_title: "Analisis Sentimen Mahasiswa".to_string(),
            candidates: items.clone(),
        };
        let raw = serialize_curation_package(&pkg).expect("serialize");
        let parsed = deserialize_curation_package(&raw).expect("deserialize");
        assert_eq!(parsed.candidates.len(), 1);
        assert_eq!(parsed.candidates[0].turnaround_days, Some(75));

        let html = generate_dospen_html_report(&items, "Analisis Sentimen Mahasiswa");
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("Jurnal Teknologi &amp; Informasi &lt;Uji&gt;"));
        assert!(html.contains("Sekitar 2,5 Bulan (75 Hari)"));
        assert!(html.contains("SINTA 2"));
        assert!(!html.contains("--"));
        assert!(!html.contains('\u{2014}'));
    }

    #[test]
    fn broken_shortlist_is_backed_up_and_readable_journals_survive() {
        let dir = std::env::temp_dir().join(format!("jsfs_broken_list_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("saved_shortlist.json");
        assert_eq!(load_saved_shortlist_from(&path).1, None);

        let item = crate::models::UiJournalItem {
            nama: "Jurnal Selamat".to_string(),
            ..Default::default()
        };
        let good = serde_json::to_string(&item).unwrap();
        let cut_off = format!("[{good},{{\"nama\":\"Jurnal Ter").into_bytes();
        let one_bad = format!("[{good},{{\"nama\":5}}]").into_bytes();
        let mut backups = Vec::new();
        for (raw, kept) in [
            (cut_off, 0),
            (one_bad, 1),
            (Vec::new(), 0),
            (vec![0xFF, 0x00, 0xFE], 0),
        ] {
            std::fs::write(&path, &raw).unwrap();
            let (items, backup) = load_saved_shortlist_from(&path);
            assert_eq!(items.len(), kept);
            let backup = backup.expect("backup");
            assert_eq!(std::fs::read(&backup).unwrap(), raw);
            assert!(!backups.contains(&backup));
            backups.push(backup);
            // The next start finds a healthy file or none, and makes no second backup.
            let (again, second) = load_saved_shortlist_from(&path);
            assert_eq!((again.len(), second), (kept, None));
            save_saved_shortlist_to(&path, std::slice::from_ref(&item)).unwrap();
        }

        // A byte order mark added by an editor is not damage.
        std::fs::write(&path, format!("\u{feff}[{good}]")).unwrap();
        let (items, backup) = load_saved_shortlist_from(&path);
        assert_eq!((items.len(), backup), (1, None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_save_keeps_the_old_shortlist() {
        let dir = std::env::temp_dir().join(format!("jsfs_failed_save_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("saved_shortlist.json");
        let item = crate::models::UiJournalItem {
            nama: "Jurnal Lama".to_string(),
            ..Default::default()
        };
        save_saved_shortlist_to(&path, &[item]).unwrap();
        // A folder in place of the temporary file makes the write fail.
        std::fs::create_dir_all(dir.join("saved_shortlist.json.tmp")).unwrap();
        assert!(save_saved_shortlist_to(&path, &[]).is_err());
        assert_eq!(load_saved_shortlist_from(&path).0[0].nama, "Jurnal Lama");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deleted_manuscript_leaves_the_file_on_disk() {
        let path = std::env::temp_dir().join(format!("jsfs_del_ms_{}.json", std::process::id()));
        let entry = |name: &str| SavedManuscriptEntry {
            file_name: name.to_string(),
            file_path: format!(r"C:\docs\{name}"),
            word_count: 10,
            extracted_title: format!("Judul {name}"),
            suggested_keywords: String::new(),
        };
        let mut list = vec![entry("rahasia.docx"), entry("lain.docx")];
        save_saved_manuscripts_to(&path, &list).unwrap();
        assert!(remove_saved_manuscript(&mut list, r"c:\docs\RAHASIA.docx"));
        assert!(!remove_saved_manuscript(&mut list, r"C:\docs\rahasia.docx"));
        save_saved_manuscripts_to(&path, &list).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("rahasia"));
        assert_eq!(load_saved_manuscripts_from(&path), [entry("lain.docx")]);
        let _ = std::fs::remove_file(&path);
    }
}
