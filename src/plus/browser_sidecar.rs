//! Native Headless Browser Sidecar (`msedge` / `chrome` / `chromium`) for JSFS+ Workstation.
//! Automatically activated when standard HTTP scraping encounters Cloudflare 403/503 or empty JS SPA shells.

use crate::plus::guard_proxy::GuardProxy;
use once_cell::sync::Lazy;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};
use tokio::sync::Semaphore;

/// Strict process concurrency limit so headless sidecars never exhaust workstation memory.
static SIDECAR_SEMAPHORE: Lazy<Semaphore> = Lazy::new(|| Semaphore::new(2));

/// Search candidate executable locations first, then fall back to `$PATH`.
pub fn detect_headless_browser_in(candidates: &[PathBuf], path_bins: &[&str]) -> Option<PathBuf> {
    for p in candidates {
        if p.is_file() {
            return Some(p.clone());
        }
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for bin in path_bins {
                let full = dir.join(bin);
                if full.is_file() {
                    return Some(full);
                }
            }
        }
    }
    None
}

/// Detect installed Chromium/Edge executable on Windows, Linux, or macOS.
pub fn detect_headless_browser() -> Option<PathBuf> {
    let mut candidates = Vec::new();

    #[cfg(target_os = "windows")]
    let path_bins: &[&str] = &["msedge.exe", "chrome.exe", "chromium.exe"];
    #[cfg(target_os = "windows")]
    {
        for env_key in ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"] {
            if let Ok(root) = std::env::var(env_key) {
                let base = std::path::Path::new(&root);
                candidates.push(base.join("Microsoft\\Edge\\Application\\msedge.exe"));
                candidates.push(base.join("Google\\Chrome\\Application\\chrome.exe"));
                candidates.push(base.join("Chromium\\Application\\chrome.exe"));
            }
        }
    }

    #[cfg(target_os = "macos")]
    let path_bins: &[&str] = &["google-chrome", "chromium", "microsoft-edge"];
    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from(
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        ));
        candidates.push(PathBuf::from(
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        ));
        candidates.push(PathBuf::from(
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    let path_bins: &[&str] = &[
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
        "microsoft-edge",
    ];
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for p in [
            "/usr/bin/google-chrome",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
            "/usr/bin/microsoft-edge",
            "/snap/bin/chromium",
        ] {
            candidates.push(PathBuf::from(p));
        }
    }

    detect_headless_browser_in(&candidates, path_bins)
}

/// Return `true` when an HTML response is an empty JS SPA shell lacking visible OJS text.
pub fn is_empty_js_spa_shell(html: &str) -> bool {
    let trimmed = html.trim();
    if trimmed.is_empty() {
        return true;
    }
    let low = trimmed.to_ascii_lowercase();
    let has_spa_marker = low.contains("id=\"app\"")
        || low.contains("id=\"root\"")
        || low.contains("__next")
        || low.contains("__nuxt")
        || low.contains("enable javascript")
        || low.contains("<noscript");
    if !has_spa_marker {
        return false;
    }
    let plain = crate::parser::focus::sanitize_html_text(trimmed);
    plain.split_whitespace().count() < 25
}

fn validate_http_url(raw: &str) -> Result<String, String> {
    let parsed = url::Url::parse(raw.trim()).map_err(|e| format!("URL tidak valid: {e}"))?;
    crate::scraper::net_guard::check_url(&parsed).map_err(|e| e.to_string())?;
    Ok(parsed.to_string())
}

const PROFILE_PREFIX: &str = "jsfs-headless-";

/// A browser profile of its own for one run, so the browser shares no cookies, logins or profile
/// lock with the browser of the user or with a second run. Removed when the run ends.
struct HeadlessProfile(PathBuf);

impl HeadlessProfile {
    fn create() -> std::io::Result<Self> {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "{PROFILE_PREFIX}{}-{}-{nanos:x}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        // Not `create_dir_all`: a folder that exists already is not ours.
        std::fs::create_dir(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(Self(dir))
    }
}

impl Drop for HeadlessProfile {
    fn drop(&mut self) {
        let dir = std::mem::take(&mut self.0);
        if std::fs::remove_dir_all(&dir).is_ok() {
            return;
        }
        // The helper processes of a browser that was just stopped hold files for a moment longer.
        let _ = std::thread::Builder::new()
            .name("jsfs-profile-cleanup".to_string())
            .spawn(move || {
                for _ in 0..20 {
                    std::thread::sleep(Duration::from_millis(500));
                    if std::fs::remove_dir_all(&dir).is_ok() || !dir.exists() {
                        return;
                    }
                }
                tracing::warn!("headless profile not removed: {}", dir.display());
            });
    }
}

/// Remove profiles that a killed app left behind. A run lasts seconds, so older ones are unused.
fn sweep_stale_profiles(temp: &Path, max_age: Duration) {
    let Ok(entries) = std::fs::read_dir(temp) else {
        return;
    };
    for entry in entries.flatten() {
        let ours = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(PROFILE_PREFIX));
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > max_age));
        if ours && stale {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Command line of one headless run.
fn headless_args(profile: &Path, proxy: std::net::SocketAddr, url: &str) -> Vec<String> {
    let mut args: Vec<String> = [
        "--headless=new",
        "--disable-gpu",
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-extensions",
        "--disable-sync",
        "--disable-background-networking",
        // Loopback skips a proxy by default, which is exactly what has to be refused.
        "--proxy-bypass-list=<-loopback>",
        "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
        "--virtual-time-budget=8000",
    ]
    .map(String::from)
    .to_vec();
    args.push(format!("--proxy-server=http://{proxy}"));
    args.push(format!("--user-data-dir={}", profile.display()));
    args.push("--dump-dom".to_string());
    args.push(url.to_string());
    args
}

/// Page rendered by the headless browser.
#[derive(Debug)]
pub struct RenderedDom {
    pub html: String,
    /// The page passed a size or depth limit, so `html` is only its first part.
    pub truncated: bool,
}

/// Read up to `cap` bytes; the flag tells whether there was more.
async fn read_capped<R: tokio::io::AsyncRead + Unpin>(
    reader: R,
    cap: usize,
) -> std::io::Result<(Vec<u8>, bool)> {
    use tokio::io::AsyncReadExt;
    let mut buf = Vec::with_capacity(64 * 1024);
    reader.take(cap as u64 + 1).read_to_end(&mut buf).await?;
    let truncated = buf.len() > cap;
    buf.truncate(cap);
    Ok((buf, truncated))
}

/// Render a target URL via local Chromium/Edge `--headless=new --dump-dom` with strict
/// concurrency bound (max 2 processes) and wall-clock timeout.
pub async fn fetch_dom_headless(raw_url: &str, timeout_secs: u64) -> Result<RenderedDom, String> {
    let clean_url = validate_http_url(raw_url)?;
    let browser = detect_headless_browser().ok_or_else(|| {
        "Peramban Chromium atau Edge tidak ditemukan di sistem untuk mode headless.".to_string()
    })?;

    let _permit = SIDECAR_SEMAPHORE
        .acquire()
        .await
        .map_err(|_| "Sidecar semaphore ditutup".to_string())?;

    static SWEEP: std::sync::Once = std::sync::Once::new();
    SWEEP.call_once(|| sweep_stale_profiles(&std::env::temp_dir(), Duration::from_secs(600)));

    let proxy = GuardProxy::start()
        .await
        .map_err(|e| format!("Gagal menyiapkan pengaman jaringan headless: {e}"))?;
    // Declared before the browser, so it is removed after the browser was stopped.
    let profile = HeadlessProfile::create()
        .map_err(|e| format!("Gagal menyiapkan profil headless terpisah: {e}"))?;

    let mut cmd = tokio::process::Command::new(&browser);
    cmd.args(headless_args(&profile.0, proxy.addr, &clean_url))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    // A stopped search or a timeout drops this future; the browser must not outlive it.
    cmd.kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Gagal menjalankan headless browser: {e}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Stdout headless browser tidak tersedia".to_string())?;

    let wait_budget = Duration::from_secs(timeout_secs.clamp(5, 20));
    let read_fut = async move {
        let (buf, truncated) = read_capped(stdout, crate::config::MAX_HTML_BYTES)
            .await
            .map_err(|e| format!("Gagal membaca DOM headless: {e}"))?;
        if truncated {
            // Nobody reads the rest, so the browser would wait on its full pipe until the timeout.
            let _ = child.start_kill();
        }
        let _ = child.wait().await;
        Ok::<(Vec<u8>, bool), String>((buf, truncated))
    };

    let (bytes, too_long) = match tokio::time::timeout(wait_budget, read_fut).await {
        Ok(res) => res?,
        Err(_) => {
            return Err("Headless browser timeout sebelum DOM selesai dirender.".to_string());
        }
    };

    let mut html = String::from_utf8_lossy(&bytes).into_owned();
    let too_deep = crate::scraper::limit_dom_depth(&mut html);
    let truncated = too_long || too_deep;
    if truncated {
        tracing::warn!("headless DOM cut (size: {too_long}, depth: {too_deep}): {clean_url}");
    }
    if crate::scraper::is_cloudflare_response(200, "", &html) {
        return Err("Halaman masih tertahan verifikasi Cloudflare di mode headless.".to_string());
    }
    if html.trim().len() < 120 {
        return Err("DOM hasil render headless kosong.".to_string());
    }
    Ok(RenderedDom { html, truncated })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_headless_browser_path_detection_and_spa_guard() {
        let dir = std::env::temp_dir().join(format!("jsfs-plus-bin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let fake_browser = dir.join("chrome_mock.exe");
        std::fs::write(&fake_browser, b"mock").expect("write mock");

        let missing = dir.join("nonexistent_edge.exe");
        let detected = detect_headless_browser_in(&[missing, fake_browser.clone()], &[]);
        assert_eq!(detected.as_deref(), Some(fake_browser.as_path()));

        let _ = std::fs::remove_dir_all(&dir);

        let spa_html = r#"<html><body><div id="root"></div><script src="/app.js"></script><noscript>Please enable JavaScript to continue.</noscript></body></html>"#;
        assert!(is_empty_js_spa_shell(spa_html));

        let ojs_html = r#"<html><body><div id="pkp_content"><h1>Jurnal Teknologi Informasi Indonesia</h1><p>Focus and scope covers software engineering, artificial intelligence, information systems, networking, cyber security, and empirical computer science studies published twice a year in May and November with free APC for students and researchers nationwide.</p></div></body></html>"#;
        assert!(!is_empty_js_spa_shell(ojs_html));

        assert!(validate_http_url("https://ejournal.kampus.ac.id/index.php/jsi").is_ok());
        assert!(validate_http_url("file:///C:/Windows/System32").is_err());
    }

    #[test]
    fn headless_refuses_local_targets() {
        for url in [
            "http://127.0.0.1:8080/",
            "http://localhost/",
            "http://169.254.169.254/",
            "http://10.0.0.1/",
            "http://192.168.1.1/",
        ] {
            assert!(validate_http_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn every_headless_run_gets_its_own_profile_and_removes_it() {
        let first = HeadlessProfile::create().unwrap();
        let second = HeadlessProfile::create().unwrap();
        assert_ne!(first.0, second.0);
        std::fs::write(first.0.join("Cookies"), b"x").unwrap();

        let proxy = "127.0.0.1:4567".parse().unwrap();
        let args = headless_args(&first.0, proxy, "https://kampus.ac.id/j?uji=1");
        assert!(args.contains(&format!("--user-data-dir={}", first.0.display())));
        assert!(args.contains(&"--proxy-server=http://127.0.0.1:4567".to_string()));
        assert!(args.contains(&"--proxy-bypass-list=<-loopback>".to_string()));
        assert_eq!(args.last().unwrap(), "https://kampus.ac.id/j?uji=1");

        let (dir, kept) = (first.0.clone(), second.0.clone());
        drop(first);
        assert!(!dir.exists());
        assert!(kept.exists(), "another run must keep its profile");
    }

    #[test]
    fn stale_profiles_are_swept_and_other_folders_kept() {
        let temp = std::env::temp_dir().join(format!("jsfs-sweep-{}", std::process::id()));
        let stale = temp.join(format!("{PROFILE_PREFIX}1-0-a"));
        let other = temp.join("another-app");
        std::fs::create_dir_all(&stale).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        sweep_stale_profiles(&temp, Duration::from_secs(600));
        assert!(stale.exists(), "a fresh profile is still in use");
        std::thread::sleep(Duration::from_millis(50));
        sweep_stale_profiles(&temp, Duration::from_millis(1));
        assert!(!stale.exists());
        assert!(other.exists());
        let _ = std::fs::remove_dir_all(&temp);
    }

    #[tokio::test]
    async fn dom_over_the_limit_is_cut_and_reported() {
        let (buf, truncated) = read_capped(&b"0123456789"[..], 4).await.unwrap();
        assert_eq!((buf.as_slice(), truncated), (&b"0123"[..], true));
        let (buf, truncated) = read_capped(&b"0123"[..], 4).await.unwrap();
        assert_eq!((buf.as_slice(), truncated), (&b"0123"[..], false));
    }

    /// Needs a browser and the internet: `cargo test --lib -- --ignored headless_live`.
    #[tokio::test]
    #[ignore]
    async fn headless_live_renders_a_public_page() {
        let dom = fetch_dom_headless("https://example.com/", 20)
            .await
            .unwrap();
        assert!(dom.html.contains("Example Domain"));
        assert!(!dom.truncated);
    }

    /// Needs a browser: a page that is allowed must not reach another local server.
    #[tokio::test]
    #[ignore]
    async fn headless_live_cannot_leave_through_a_redirect_or_script() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let secret = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let secret_addr = secret.local_addr().unwrap();
        let reached = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = reached.clone();
        tokio::spawn(async move {
            while secret.accept().await.is_ok() {
                flag.store(true, Ordering::SeqCst);
            }
        });
        let open = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open_addr = open.local_addr().unwrap();
        crate::scraper::net_guard::allow_test_server(open_addr);
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = open.accept().await {
                let mut buf = [0u8; 2048];
                let _ = sock.read(&mut buf).await;
                let body = format!(
                    "<html><body><h1>Jurnal Uji Headless</h1><p>{}</p><img src='http://{secret_addr}/a.png'><iframe src='http://localhost:{}/'></iframe><script>fetch('http://{secret_addr}/x',{{mode:'no-cors'}}).catch(()=>{{}})</script></body></html>",
                    "isi ".repeat(60),
                    secret_addr.port()
                );
                let _ = sock.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
            }
        });
        let dom = fetch_dom_headless(&format!("http://{open_addr}/"), 20)
            .await
            .unwrap();
        assert!(dom.html.contains("Jurnal Uji Headless"));
        assert!(!reached.load(Ordering::SeqCst), "local server was reached");
    }
}
