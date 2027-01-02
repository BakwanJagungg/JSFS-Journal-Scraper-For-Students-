//! Lightweight GitHub release checker and SHA-256 verified self-updater for JSFS.
//! Spawns a dedicated background OS thread on startup; completely panic-safe.

#[cfg(any(target_os = "windows", unix))]
use crate::config::is_dir_writable;
use crate::engine::{EngineEvent, EventSink};
#[cfg(target_os = "windows")]
use std::io::Read;
#[cfg(any(target_os = "windows", unix))]
use std::path::{Path, PathBuf};

use std::sync::Mutex;
use std::time::{Duration, Instant};

const RELEASE_DOWNLOAD_BASE: &str =
    "https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/download";
const REPO_RELEASES_LATEST_WEB: &str =
    "https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/latest";
const REPO_RELEASES_ATOM_WEB: &str =
    "https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases.atom";
const REPO_RELEASES_API: &str =
    "https://api.github.com/repos/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases?per_page=15";
/// Ed25519 public key of the release workflow, as hex. The private half exists only as the
/// repository secret `UPDATE_SIGNING_KEY` and in the offline copy of the maintainer.
const UPDATE_PUBLIC_KEY: &str = "d71034ac7c00b12183e3a55cb7141e56adec8e9362d241c361bcdb89e3fb6290";
const UPDATE_USER_AGENT: &str = "JSFS-Desktop-Updater";
const UPDATE_CACHE_TTL_SECS: u64 = 15 * 60;

static MANUAL_UPDATE_CACHE: once_cell::sync::Lazy<
    Mutex<Option<(Instant, crate::engine::ManualUpdateResult)>>,
> = once_cell::sync::Lazy::new(|| Mutex::new(None));

/// Check whether a GitHub release tag belongs to the active edition channel (`v*` vs `plus-v*`).
pub fn tag_matches_edition_channel(tag: &str, is_plus: bool) -> bool {
    let t = tag.trim();
    if is_plus {
        t.starts_with("plus-v")
    } else {
        t.starts_with('v') && !t.starts_with("plus-")
    }
}

/// Compare two semver strings (`v4.16.2` or `plus-v5.0.0` vs `5.0.0-plus`).
pub fn is_newer_version(latest_tag: &str, current_version: &str) -> bool {
    fn parse(s: &str) -> (u32, u32, u32) {
        let clean = s
            .trim()
            .trim_start_matches("plus-")
            .trim_start_matches('v')
            .split('-')
            .next()
            .unwrap_or("");
        let mut parts = clean.splitn(3, '.').map(|p| p.parse::<u32>().unwrap_or(0));
        (
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        )
    }
    parse(latest_tag) > parse(current_version)
}

/// Remove any leftover `jsfs.exe.old` created during a previous Windows self-update.
#[cfg(target_os = "windows")]
pub fn cleanup_old_updater_binary() {
    if let Ok(exe_path) = std::env::current_exe() {
        let old_path = old_backup_path(&exe_path);
        if old_path.exists() {
            let _ = std::fs::remove_file(&old_path);
        }
    }
}

/// No-op on Unix platforms (archive updates do not leave `.old` executable backups).
#[cfg(not(target_os = "windows"))]
pub fn cleanup_old_updater_binary() {}

#[cfg(target_os = "windows")]
fn old_backup_path(exe_path: &Path) -> PathBuf {
    let mut os = exe_path.as_os_str().to_os_string();
    os.push(".old");
    PathBuf::from(os)
}

/// Pure-Rust FIPS 180-4 SHA-256 digest returned as lowercase 64-character hex string.
pub fn compute_sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, &word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut digest = [0u8; 32];
    for (i, val) in h.iter().enumerate() {
        digest[i * 4..(i + 1) * 4].copy_from_slice(&val.to_be_bytes());
    }
    hex::encode(digest)
}

/// Extract expected SHA-256 hex digest for `filename` from `SHA256SUMS.txt`.
pub fn parse_sha256sums(sums_txt: &str, filename: &str) -> Option<String> {
    let target = filename.trim();
    for line in sums_txt.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(file_part) = parts.next() else {
            continue;
        };
        let clean_file = file_part.trim_start_matches('*');
        if clean_file.eq_ignore_ascii_case(target)
            && hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// Verify downloaded bytes against `SHA256SUMS.txt` entry for `filename`.
pub fn verify_sha256_checksum(data: &[u8], sums_txt: &str, filename: &str) -> Result<(), String> {
    let expected = parse_sha256sums(sums_txt, filename).ok_or_else(|| {
        format!("Hash SHA-256 untuk {filename} tidak ditemukan di SHA256SUMS.txt")
    })?;
    let actual = compute_sha256_hex(data);
    if actual != expected {
        return Err(format!(
            "Verifikasi SHA-256 gagal untuk {filename} (diharapkan {}, didapat {}).",
            &expected[..12],
            &actual[..12]
        ));
    }
    Ok(())
}

/// Check the signature of `SHA256SUMS.txt` and return its text.
///
/// `signature_hex` is the content of `SHA256SUMS.txt.sig`: an Ed25519 signature over the exact
/// bytes of `sums`, as 128 hex digits. The signed text must also name the release it belongs to
/// (`# tag: v4.18.7`), so a correctly signed older release cannot be served under a newer tag.
pub fn verify_signed_sums(
    sums: &[u8],
    signature_hex: &str,
    tag: &str,
    public_key_hex: &str,
) -> Result<String, String> {
    const REFUSED: &str = "Tanda tangan pembaruan tidak valid; pembaruan dibatalkan demi keamanan.";
    let signature = hex::decode(signature_hex.trim()).map_err(|_| REFUSED)?;
    let key = hex::decode(public_key_hex).map_err(|_| REFUSED)?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(sums, &signature)
        .map_err(|_| REFUSED)?;
    let text = String::from_utf8(sums.to_vec()).map_err(|_| REFUSED)?;
    let signed_tag = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("# tag:"))
        .map(str::trim);
    if signed_tag != Some(tag) {
        return Err(format!(
            "Tanda tangan pembaruan bukan untuk rilis {tag}; pembaruan dibatalkan demi keamanan."
        ));
    }
    Ok(text)
}

/// Download `SHA256SUMS.txt` with its signature. Any missing or invalid part is an error, and
/// nothing else may be downloaded or installed before this succeeds.
async fn fetch_signed_sums(
    client: &reqwest::Client,
    release_base: &str,
    tag: &str,
    is_plus: bool,
) -> Result<String, String> {
    if !tag_matches_edition_channel(tag, is_plus)
        || !is_newer_version(tag, crate::config::APP_VERSION)
    {
        return Err(format!("{tag} bukan pembaruan untuk edisi ini."));
    }
    let sums_url = format!("{release_base}/{tag}/SHA256SUMS.txt");
    let sums = download_bytes(client, &sums_url)
        .await
        .map_err(|e| format!("SHA256SUMS.txt belum tersedia: {e}"))?;
    let signature = download_bytes(client, &format!("{sums_url}.sig"))
        .await
        .map_err(|e| {
            format!(
                "Tanda tangan pembaruan tidak tersedia; pembaruan dibatalkan demi keamanan. {e}"
            )
        })?;
    verify_signed_sums(
        &sums,
        &String::from_utf8_lossy(&signature),
        tag,
        UPDATE_PUBLIC_KEY,
    )
}

/// Spawn a one-shot background update check against the GitHub releases API.
/// Results are delivered via `sink` as `EngineEvent::UpdateAvailable(tag, body_snippet)`.
pub fn spawn_update_check(sink: EventSink) {
    std::thread::Builder::new()
        .name("jsfs-updater".to_string())
        .spawn(move || {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    rt.block_on(async {
                        if let Some((tag, body)) = check_for_update().await {
                            if is_newer_version(&tag, crate::config::APP_VERSION) {
                                sink.send(EngineEvent::UpdateAvailable(tag, body));
                            }
                        }
                    });
                }
            }));
        })
        .ok();
}

/// Spawn background self-update flow for `tag` with SHA-256 verification.
pub fn spawn_self_update(tag: String, sink: EventSink) {
    std::thread::Builder::new()
        .name("jsfs-self-update".to_string())
        .spawn(move || {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let res = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| format!("Gagal inisialisasi runtime pembaruan: {e}"))
                    .and_then(|rt| rt.block_on(perform_self_update(&tag, &sink)));
                if let Err(err) = res {
                    sink.send(EngineEvent::UpdateFailed(err));
                }
            }));
        })
        .ok();
}

#[cfg(target_os = "windows")]
async fn perform_self_update(tag: &str, sink: &EventSink) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(90))
        .user_agent("JSFS-Self-Updater")
        .build()
        .map_err(|e| format!("Gagal membuat klien HTTP: {e}"))?;

    sink.send(EngineEvent::UpdateProgress(
        "Memverifikasi tanda tangan rilis...".to_string(),
    ));
    let sums_txt = fetch_signed_sums(
        &client,
        RELEASE_DOWNLOAD_BASE,
        tag,
        crate::config::IS_PLUS_EDITION,
    )
    .await?;

    let current_exe =
        std::env::current_exe().map_err(|e| format!("Gagal mendeteksi lokasi executable: {e}"))?;
    let exe_dir = current_exe
        .parent()
        .ok_or_else(|| "Folder executable tidak valid".to_string())?;
    let writable = is_dir_writable(exe_dir);
    let is_x86 = cfg!(target_arch = "x86");

    if writable {
        let is_plus = crate::config::IS_PLUS_EDITION;
        let asset_name = if is_plus {
            "JSFS-Plus-windows-x64-portable.zip"
        } else if is_x86 {
            "JSFS-windows-x86-portable.zip"
        } else {
            "jsfs.exe"
        };
        sink.send(EngineEvent::UpdateProgress(format!(
            "Mengunduh {asset_name} ({tag})..."
        )));
        let asset_bytes = download_bytes(
            &client,
            &format!("{RELEASE_DOWNLOAD_BASE}/{tag}/{asset_name}"),
        )
        .await?;

        sink.send(EngineEvent::UpdateProgress(
            "Memverifikasi integritas SHA-256...".to_string(),
        ));
        verify_sha256_checksum(&asset_bytes, &sums_txt, asset_name)?;

        let new_exe_bytes = if is_x86 || is_plus {
            extract_exe_from_zip(&asset_bytes)?
        } else {
            asset_bytes
        };

        sink.send(EngineEvent::UpdateProgress(
            "Memasang biner baru dan memulai ulang JSFS...".to_string(),
        ));
        let old_path = old_backup_path(&current_exe);
        if old_path.exists() {
            let _ = std::fs::remove_file(&old_path);
        }
        std::fs::rename(&current_exe, &old_path)
            .map_err(|e| format!("Gagal mencadangkan biner lama: {e}"))?;
        if let Err(e) = std::fs::write(&current_exe, &new_exe_bytes) {
            let _ = std::fs::rename(&old_path, &current_exe);
            return Err(format!("Gagal menulis biner baru: {e}"));
        }

        std::process::Command::new(&current_exe)
            .spawn()
            .map_err(|e| format!("Biner berhasil diganti, tetapi gagal restart otomatis: {e}"))?;
        std::process::exit(0);
    } else {
        let installer_name = if crate::config::IS_PLUS_EDITION {
            "JSFS-Plus-windows-x64-setup.exe"
        } else if is_x86 {
            "JSFS-windows-x86-portable.zip"
        } else {
            "JSFS-windows-x64-setup.exe"
        };
        sink.send(EngineEvent::UpdateProgress(format!(
            "Direktori read-only; mengunduh {installer_name}..."
        )));
        let asset_bytes = download_bytes(
            &client,
            &format!("{RELEASE_DOWNLOAD_BASE}/{tag}/{installer_name}"),
        )
        .await?;

        sink.send(EngineEvent::UpdateProgress(
            "Memverifikasi integritas SHA-256...".to_string(),
        ));
        verify_sha256_checksum(&asset_bytes, &sums_txt, installer_name)?;

        let out_path = std::env::temp_dir().join(installer_name);
        std::fs::write(&out_path, &asset_bytes)
            .map_err(|e| format!("Gagal menyimpan installer ke folder sementara: {e}"))?;

        if !is_x86 {
            std::process::Command::new(&out_path)
                .spawn()
                .map_err(|e| format!("Gagal menjalankan installer: {e}"))?;
            std::process::exit(0);
        } else {
            sink.send(EngineEvent::Toast(format!(
                "Pembaruan terverifikasi tersimpan di {}",
                out_path.display()
            )));
            sink.send(EngineEvent::UpdateProgress(String::new()));
            Ok(())
        }
    }
}

/// Resolve release archive filename for Unix platforms across Standard and Plus editions.
pub fn unix_release_asset_for_edition(os: &str, arch: &str, is_plus: bool) -> Option<&'static str> {
    match (os, arch, is_plus) {
        ("linux", "x86_64", false) => Some("JSFS-linux-x64.tar.gz"),
        ("macos", "aarch64", false) => Some("JSFS-macos-arm64-preview.tar.gz"),
        ("macos", "x86_64", false) => Some("JSFS-macos-x64-preview.tar.gz"),
        ("linux", "x86_64", true) => Some("JSFS-Plus-linux-x64.tar.gz"),
        ("macos", "aarch64", true) => Some("JSFS-Plus-macos-arm64-preview.tar.gz"),
        ("macos", "x86_64", true) => Some("JSFS-Plus-macos-x64-preview.tar.gz"),
        _ => None,
    }
}

/// Resolve the release archive asset filename for Unix platforms (`linux` / `macos`).
pub fn unix_release_asset_for(os: &str, arch: &str) -> Option<&'static str> {
    unix_release_asset_for_edition(os, arch, crate::config::IS_PLUS_EDITION)
}

#[cfg(unix)]
fn find_unix_binary_in_dir(dir: &Path) -> Option<PathBuf> {
    let names: &[&str] = if crate::config::IS_PLUS_EDITION {
        &["jsfs-plus", "jsfs"]
    } else {
        &["jsfs"]
    };
    for name in names {
        let direct = dir.join(name);
        if direct.is_file() {
            return Some(direct);
        }
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                for name in names {
                    let nested = p.join(name);
                    if nested.is_file() {
                        return Some(nested);
                    }
                }
            }
        }
    }
    None
}

#[cfg(unix)]
async fn perform_self_update(tag: &str, sink: &EventSink) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let asset_name = unix_release_asset_for(std::env::consts::OS, std::env::consts::ARCH);

    if let Some(name) = asset_name {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(90))
            .user_agent("JSFS-Self-Updater")
            .build()
            .map_err(|e| format!("Gagal membuat klien HTTP: {e}"))?;

        sink.send(EngineEvent::UpdateProgress(
            "Memverifikasi tanda tangan rilis...".to_string(),
        ));
        let sums_txt = fetch_signed_sums(
            &client,
            RELEASE_DOWNLOAD_BASE,
            tag,
            crate::config::IS_PLUS_EDITION,
        )
        .await?;
        if parse_sha256sums(&sums_txt, name).is_some() {
            sink.send(EngineEvent::UpdateProgress(format!(
                "Mengunduh {name} ({tag})..."
            )));
            let bytes =
                download_bytes(&client, &format!("{RELEASE_DOWNLOAD_BASE}/{tag}/{name}")).await?;
            sink.send(EngineEvent::UpdateProgress(
                "Memverifikasi integritas SHA-256...".to_string(),
            ));
            verify_sha256_checksum(&bytes, &sums_txt, name)?;

            let work_dir = std::env::temp_dir().join(format!("jsfs-upd-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&work_dir);
            std::fs::create_dir_all(&work_dir)
                .map_err(|e| format!("Gagal menyiapkan folder ekstraksi: {e}"))?;

            let archive_path = work_dir.join(name);
            std::fs::write(&archive_path, &bytes)
                .map_err(|e| format!("Gagal menyimpan arsip pembaruan: {e}"))?;

            if let Ok(current_exe) = std::env::current_exe() {
                if let Some(exe_dir) = current_exe.parent() {
                    if is_dir_writable(exe_dir) {
                        sink.send(EngineEvent::UpdateProgress(
                            "Mengekstrak arsip pembaruan...".to_string(),
                        ));
                        let extract_out = std::process::Command::new("tar")
                            .arg("-xzf")
                            .arg(&archive_path)
                            .arg("-C")
                            .arg(&work_dir)
                            .output()
                            .map_err(|e| format!("Gagal menjalankan tar untuk ekstraksi: {e}"))?;

                        if extract_out.status.success() {
                            if let Some(extracted_bin) = find_unix_binary_in_dir(&work_dir) {
                                let staged_bin =
                                    exe_dir.join(format!(".jsfs-new-{}", std::process::id()));
                                std::fs::copy(&extracted_bin, &staged_bin)
                                    .map_err(|e| format!("Gagal menyalin biner pembaruan: {e}"))?;
                                let mut perms = std::fs::metadata(&staged_bin)
                                    .map_err(|e| format!("Gagal membaca metadata izin file: {e}"))?
                                    .permissions();
                                perms.set_mode(0o755);
                                std::fs::set_permissions(&staged_bin, perms)
                                    .map_err(|e| format!("Gagal mengatur izin eksekusi: {e}"))?;

                                sink.send(EngineEvent::UpdateProgress(
                                    "Memasang biner baru dan memulai ulang JSFS...".to_string(),
                                ));
                                if let Err(e) = std::fs::rename(&staged_bin, &current_exe) {
                                    let _ = std::fs::remove_file(&staged_bin);
                                    return Err(format!("Gagal mengganti biner aktif: {e}"));
                                }
                                let _ = std::fs::remove_dir_all(&work_dir);
                                std::process::Command::new(&current_exe)
                                    .spawn()
                                    .map_err(|e| {
                                        format!(
                                            "Biner diperbarui, namun gagal restart otomatis: {e}"
                                        )
                                    })?;
                                std::process::exit(0);
                            }
                        }
                    }
                }
            }

            sink.send(EngineEvent::Toast(format!(
                "Arsip pembaruan terverifikasi tersimpan di {}",
                archive_path.display()
            )));
            sink.send(EngineEvent::UpdateProgress(String::new()));
            return Ok(());
        }
    }

    let release_page = format!(
        "https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/tag/{tag}"
    );
    crate::engine::file_ops::open_with_os(&release_page)
        .map_err(|e| format!("Gagal membuka halaman rilis GitHub: {e}"))?;
    sink.send(EngineEvent::Toast(format!(
        "Halaman rilis {tag} dibuka di browser sistem."
    )));
    sink.send(EngineEvent::UpdateProgress(String::new()));
    Ok(())
}

#[cfg(all(not(target_os = "windows"), not(unix)))]
async fn perform_self_update(tag: &str, sink: &EventSink) -> Result<(), String> {
    let release_page = format!(
        "https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/tag/{tag}"
    );
    crate::engine::file_ops::open_with_os(&release_page)
        .map_err(|e| format!("Gagal membuka halaman rilis GitHub: {e}"))?;
    sink.send(EngineEvent::UpdateProgress(String::new()));
    Ok(())
}

async fn download_bytes(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Gagal mengunduh aset rilis: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Server mengembalikan status HTTP {} saat mengunduh aset.",
            resp.status()
        ));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Gagal membaca stream unduhan: {e}"))?;
    Ok(bytes.to_vec())
}

#[cfg(target_os = "windows")]
fn extract_exe_from_zip(zip_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let expected = if crate::config::IS_PLUS_EDITION {
        "jsfs-plus.exe"
    } else {
        "jsfs.exe"
    };
    extract_named_exe_from_zip(zip_bytes, expected, MAX_UPDATE_EXE_BYTES)
}
/// Maximum size accepted for the binary extracted from an update archive (anti zip-bomb).
#[cfg(target_os = "windows")]
const MAX_UPDATE_EXE_BYTES: u64 = 64 * 1024 * 1024;

/// Extract exactly the expected executable (matched by file name, never by suffix) from a ZIP.
#[cfg(target_os = "windows")]
fn extract_named_exe_from_zip(
    zip_bytes: &[u8],
    expected: &str,
    max_bytes: u64,
) -> Result<Vec<u8>, String> {
    let cursor = std::io::Cursor::new(zip_bytes);
    let mut archive =
        zip::ZipArchive::new(cursor).map_err(|e| format!("Gagal membuka arsip ZIP: {e}"))?;
    for i in 0..archive.len() {
        let file = archive
            .by_index(i)
            .map_err(|e| format!("Gagal membaca entri ZIP: {e}"))?;
        if file.is_dir() {
            continue;
        }
        let base = file.name().rsplit(['/', '\\']).next().unwrap_or("");
        if !base.eq_ignore_ascii_case(expected) {
            continue;
        }
        if file.size() > max_bytes {
            return Err(format!(
                "{expected} di dalam arsip melebihi batas {} MB; pembaruan dibatalkan.",
                max_bytes / (1024 * 1024)
            ));
        }
        let mut buf = Vec::new();
        file.take(max_bytes + 1)
            .read_to_end(&mut buf)
            .map_err(|e| format!("Gagal mengekstrak {expected} dari ZIP: {e}"))?;
        if buf.len() as u64 > max_bytes {
            return Err(format!(
                "{expected} di dalam arsip melebihi batas {} MB; pembaruan dibatalkan.",
                max_bytes / (1024 * 1024)
            ));
        }
        return Ok(buf);
    }
    Err(format!(
        "Berkas {expected} tidak ditemukan di dalam arsip ZIP."
    ))
}

/// Extract tag segment from a redirected GitHub Release URL such as
/// `https://github.com/.../releases/tag/v4.18.0` or `.../releases/tag/plus-v5.2.0`.
pub fn extract_tag_from_release_url(final_url: &str) -> Option<String> {
    let marker = "/releases/tag/";
    let idx = final_url.find(marker)?;
    let raw = &final_url[idx + marker.len()..];
    let tag = raw.split(['?', '#', '/', '"', '\'', '<']).next()?.trim();
    if tag.is_empty() {
        None
    } else {
        Some(tag.to_string())
    }
}

/// Extract newest release tag matching `is_plus` channel from GitHub public `releases.atom` / HTML.
pub fn extract_matching_tag_from_feed(body: &str, is_plus: bool) -> Option<String> {
    let marker = "/releases/tag/";
    let mut rest = body;
    while let Some(pos) = rest.find(marker) {
        let after = &rest[pos + marker.len()..];
        let tag = after
            .split(['"', '\'', '<', '>', '?', '#', ' ', '\n', '\r'])
            .next()
            .unwrap_or("")
            .trim();
        if !tag.is_empty() && tag_matches_edition_channel(tag, is_plus) {
            return Some(tag.to_string());
        }
        rest = after;
    }
    None
}

async fn resolve_tag_via_github_web(
    client: &reqwest::Client,
    is_plus: bool,
) -> Result<String, u16> {
    // 1. Follow redirect on /releases/latest (zero API rate-limit)
    if let Ok(resp) = client
        .get(REPO_RELEASES_LATEST_WEB)
        .header("Accept", "text/html")
        .send()
        .await
    {
        let status = resp.status().as_u16();
        if status == 403 || status == 429 {
            return Err(status);
        }
        if resp.status().is_success() {
            if let Some(tag) = extract_tag_from_release_url(resp.url().as_str()) {
                if tag_matches_edition_channel(&tag, is_plus) {
                    return Ok(tag);
                }
            }
        }
    }

    // 2. Public releases.atom feed resolves dual-track channels (v* vs plus-v*) without API quota
    if let Ok(resp) = client
        .get(REPO_RELEASES_ATOM_WEB)
        .header("Accept", "application/atom+xml,text/xml")
        .send()
        .await
    {
        let status = resp.status().as_u16();
        if status == 403 || status == 429 {
            return Err(status);
        }
        if resp.status().is_success() {
            if let Ok(xml) = resp.text().await {
                if let Some(tag) = extract_matching_tag_from_feed(&xml, is_plus) {
                    return Ok(tag);
                }
            }
        }
    }

    Err(0)
}

pub async fn check_for_update() -> Option<(String, String)> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .user_agent(UPDATE_USER_AGENT)
        .build()
        .ok()?;
    let is_plus = crate::config::IS_PLUS_EDITION;

    // Rate-limit-free GitHub Web redirect / Atom feed first
    if let Ok(tag) = resolve_tag_via_github_web(&client, is_plus).await {
        return Some((tag, String::new()));
    }

    // Secondary fallback: GitHub REST API (ignored cleanly on 403/429)
    let resp = client
        .get(REPO_RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .ok()?;

    if !resp.status().is_success() {
        return None;
    }

    let releases: serde_json::Value = resp.json().await.ok()?;
    let arr = releases.as_array()?;
    for rel in arr {
        if rel["draft"].as_bool().unwrap_or(false) {
            continue;
        }
        let Some(tag) = rel["tag_name"].as_str() else {
            continue;
        };
        if !tag_matches_edition_channel(tag, is_plus) {
            continue;
        }
        let body: String = rel["body"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(220)
            .collect();
        return Some((tag.to_string(), body));
    }

    None
}

fn friendly_rate_limit_message(status: u16) -> String {
    if status == 403 || status == 429 {
        "Pemeriksaan otomatis sedang dibatasi jaringan. Silakan klik tombol Buka Rilis untuk memeriksa versi terbaru langsung di GitHub.".to_string()
    } else {
        "Belum dapat memeriksa pembaruan otomatis saat ini. Silakan klik tombol Buka Rilis untuk memeriksa versi terbaru langsung di GitHub.".to_string()
    }
}

/// On-demand non-blocking release check triggered from `Panduan & Tentang`.
/// Uses rate-limit-free GitHub Web redirects + 15-minute memory cache before API fallback.
pub fn spawn_manual_about_update_check(sink: crate::engine::EventSink) {
    if let Ok(guard) = MANUAL_UPDATE_CACHE.lock() {
        if let Some((cached_at, cached_res)) = guard.as_ref() {
            if cached_at.elapsed() < Duration::from_secs(UPDATE_CACHE_TTL_SECS) {
                sink.send(crate::engine::EngineEvent::ManualUpdateStatus(
                    cached_res.clone(),
                ));
                return;
            }
        }
    }

    sink.send(crate::engine::EngineEvent::ManualUpdateStatus(
        crate::engine::ManualUpdateResult::Checking,
    ));
    std::thread::Builder::new()
        .name("jsfs-about-update".to_string())
        .spawn(move || {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    let res = rt.block_on(check_latest_release_for_about());
                    if matches!(
                        res,
                        crate::engine::ManualUpdateResult::UpToDate { .. }
                            | crate::engine::ManualUpdateResult::UpdateAvailable { .. }
                    ) {
                        if let Ok(mut guard) = MANUAL_UPDATE_CACHE.lock() {
                            *guard = Some((Instant::now(), res.clone()));
                        }
                    }
                    sink.send(crate::engine::EngineEvent::ManualUpdateStatus(res));
                } else {
                    sink.send(crate::engine::EngineEvent::ManualUpdateStatus(
                        crate::engine::ManualUpdateResult::Error(friendly_rate_limit_message(0)),
                    ));
                }
            }));
        })
        .ok();
}

pub async fn check_latest_release_for_about() -> crate::engine::ManualUpdateResult {
    use crate::engine::ManualUpdateResult;

    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .user_agent(UPDATE_USER_AGENT)
        .build()
    else {
        return ManualUpdateResult::Error(friendly_rate_limit_message(0));
    };

    let is_plus = crate::config::IS_PLUS_EDITION;

    // 1. Primary rate-limit-free path: github.com web redirect & public Atom feed
    match resolve_tag_via_github_web(&client, is_plus).await {
        Ok(tag) => {
            let html_url = format!(
                "https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/tag/{tag}"
            );
            if is_newer_version(&tag, crate::config::APP_VERSION) {
                return ManualUpdateResult::UpdateAvailable {
                    latest_tag: tag,
                    body: String::new(),
                    html_url,
                };
            }
            return ManualUpdateResult::UpToDate {
                latest_tag: tag,
                html_url,
            };
        }
        Err(status @ (403 | 429)) => {
            return ManualUpdateResult::Error(friendly_rate_limit_message(status));
        }
        Err(_) => {}
    }

    // 2. Fallback path: api.github.com (never expose raw HTTP 403/429 error to student UI)
    match client
        .get(REPO_RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    {
        Ok(resp) => {
            let status = resp.status().as_u16();
            if status == 403 || status == 429 {
                return ManualUpdateResult::Error(friendly_rate_limit_message(status));
            }
            if !resp.status().is_success() {
                return ManualUpdateResult::Error(friendly_rate_limit_message(status));
            }
            if let Ok(releases) = resp.json::<serde_json::Value>().await {
                if let Some(arr) = releases.as_array() {
                    for rel in arr {
                        if rel["draft"].as_bool().unwrap_or(false) {
                            continue;
                        }
                        let Some(tag) = rel["tag_name"].as_str() else {
                            continue;
                        };
                        if !tag_matches_edition_channel(tag, is_plus) {
                            continue;
                        }
                        let html_url = rel["html_url"]
                            .as_str()
                            .unwrap_or(REPO_RELEASES_LATEST_WEB)
                            .to_string();
                        let body: String = rel["body"]
                            .as_str()
                            .unwrap_or("")
                            .chars()
                            .take(220)
                            .collect();
                        if is_newer_version(tag, crate::config::APP_VERSION) {
                            return ManualUpdateResult::UpdateAvailable {
                                latest_tag: tag.to_string(),
                                body,
                                html_url,
                            };
                        }
                        return ManualUpdateResult::UpToDate {
                            latest_tag: tag.to_string(),
                            html_url,
                        };
                    }
                }
            }
            ManualUpdateResult::Error(friendly_rate_limit_message(0))
        }
        Err(_) => ManualUpdateResult::Error(friendly_rate_limit_message(0)),
    }
}

// ─── Unit Tests ───────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::{
        compute_sha256_hex, is_newer_version, parse_sha256sums, tag_matches_edition_channel,
        unix_release_asset_for, unix_release_asset_for_edition, verify_sha256_checksum,
    };

    #[cfg(target_os = "windows")]
    fn zip_with(entries: &[(&str, usize)]) -> Vec<u8> {
        use std::io::Write;
        let mut cur = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut cur);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            for (name, len) in entries {
                zw.start_file(*name, opts).unwrap();
                zw.write_all(&vec![b'x'; *len]).unwrap();
            }
            zw.finish().unwrap();
        }
        cur.into_inner()
    }

    use super::{fetch_signed_sums, verify_signed_sums, UPDATE_PUBLIC_KEY};
    use ring::signature::{Ed25519KeyPair, KeyPair};

    fn test_key() -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap()
    }

    fn sums_for(tag: &str) -> String {
        format!("# tag: {tag}\n{}  jsfs.exe\n", compute_sha256_hex(b"biner"))
    }

    #[test]
    fn only_a_valid_signature_for_this_release_passes() {
        let key = test_key();
        let public = hex::encode(key.public_key());
        let sums = sums_for("v99.0.0");
        let sig = hex::encode(key.sign(sums.as_bytes()));
        let check = |sums: &str, sig: &str, tag: &str, public: &str| {
            verify_signed_sums(sums.as_bytes(), sig, tag, public)
        };

        let text = check(&sums, &format!("{sig}\n"), "v99.0.0", &public).unwrap();
        // The tag line does not disturb the checksum lookup, here or in older versions.
        assert!(verify_sha256_checksum(b"biner", &text, "jsfs.exe").is_ok());

        // Changed file, changed, cut, missing or unreadable signature, another key.
        assert!(check(&sums.replace("jsfs", "jsfx"), &sig, "v99.0.0", &public).is_err());
        let flipped = format!(
            "{}{}",
            if sig.starts_with('0') { "1" } else { "0" },
            &sig[1..]
        );
        assert!(check(&sums, &flipped, "v99.0.0", &public).is_err());
        assert!(check(&sums, &sig[..126], "v99.0.0", &public).is_err());
        assert!(check(&sums, "", "v99.0.0", &public).is_err());
        assert!(check(&sums, "<html>404</html>", "v99.0.0", &public).is_err());
        assert!(check(&sums, &sig, "v99.0.0", UPDATE_PUBLIC_KEY).is_err());

        // Correctly signed, but for another release or for none.
        assert!(check(&sums, &sig, "v99.0.1", &public).is_err());
        let untagged = format!("{}  jsfs.exe\n", compute_sha256_hex(b"biner"));
        let sig = hex::encode(key.sign(untagged.as_bytes()));
        assert!(check(&untagged, &sig, "v99.0.0", &public).is_err());
    }

    #[test]
    fn embedded_public_key_is_well_formed() {
        assert_eq!(hex::decode(UPDATE_PUBLIC_KEY).unwrap().len(), 32);
    }

    /// Made with the OpenSSL command of the release workflow and the real signing key.
    #[test]
    fn openssl_signature_matches_the_embedded_key() {
        let sums = "# tag: v0.0.0-uji\n";
        let sig = "5c65ad2dbc19f8449bc580a6b53ebf9688d9629dbc9d0c68e09b0e8fcf98b65fa00ff1e20c2f2df39dec210fda74bfd6ae8a3dcb3d228b8752dc96635835fc04";
        assert!(verify_signed_sums(sums.as_bytes(), sig, "v0.0.0-uji", UPDATE_PUBLIC_KEY).is_ok());
    }

    /// Serve fixed answers for the two files of a release.
    async fn release_server(sums: String, signature: Option<String>) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let wants_sig = String::from_utf8_lossy(&buf[..n]).contains(".sig ");
                let body = if wants_sig {
                    signature.clone()
                } else {
                    Some(sums.clone())
                };
                let (status, body) = match body {
                    Some(body) => (200, body),
                    None => (404, String::new()),
                };
                let _ = sock
                    .write_all(
                        format!(
                            "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await;
            }
        });
        base
    }

    #[tokio::test]
    async fn update_stops_when_the_signature_is_missing_or_foreign() {
        let client = reqwest::Client::new();
        let tag = "plus-v99.0.0";
        let missing = release_server(sums_for(tag), None).await;
        let err = fetch_signed_sums(&client, &missing, tag, true)
            .await
            .unwrap_err();
        assert!(
            err.contains("Tanda tangan pembaruan tidak tersedia"),
            "{err}"
        );

        let foreign = hex::encode(test_key().sign(sums_for(tag).as_bytes()));
        let base = release_server(sums_for(tag), Some(foreign)).await;
        let err = fetch_signed_sums(&client, &base, tag, true)
            .await
            .unwrap_err();
        assert!(err.contains("tidak valid"), "{err}");

        // An older release or one of the other edition is not an update at all.
        for other in ["plus-v1.0.0", "v99.0.0"] {
            assert!(fetch_signed_sums(&client, &base, other, true)
                .await
                .is_err());
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn test_extract_named_exe_matches_exact_name_only() {
        use super::extract_named_exe_from_zip;
        let zip = zip_with(&[
            ("evil-jsfs.exe", 10),
            ("pkg/jsfs.exe", 20),
            ("README.md", 5),
        ]);
        let out = extract_named_exe_from_zip(&zip, "jsfs.exe", 1024).unwrap();
        assert_eq!(out.len(), 20);
        let only_suffix = zip_with(&[("notjsfs.exe", 10)]);
        assert!(extract_named_exe_from_zip(&only_suffix, "jsfs.exe", 1024).is_err());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn test_extract_named_exe_enforces_size_limit() {
        use super::extract_named_exe_from_zip;
        let zip = zip_with(&[("jsfs.exe", 4096)]);
        let err = extract_named_exe_from_zip(&zip, "jsfs.exe", 1024).unwrap_err();
        assert!(err.contains("melebihi batas"));
        assert!(extract_named_exe_from_zip(&zip, "jsfs.exe", 4096).is_ok());
    }

    #[test]
    fn test_is_newer_version() {
        assert!(is_newer_version("v4.11.1", "4.11.0"));
        assert!(is_newer_version("v4.11.0", "4.10.0"));
        assert!(is_newer_version("v4.10.1", "4.10.0"));
        assert!(is_newer_version("v5.0.0", "4.10.0"));
        assert!(!is_newer_version("v4.10.0", "4.10.0"));
        assert!(!is_newer_version("v4.9.1", "4.10.0"));
        assert!(!is_newer_version("v4.10.0", "v4.10.0"));
        assert!(is_newer_version("v4.10.1", "v4.10.0"));
        assert!(is_newer_version("plus-v5.0.1", "5.0.0-plus"));
        assert!(!is_newer_version("plus-v5.0.0", "5.0.0-plus"));
        assert!(tag_matches_edition_channel("v4.16.2", false));
        assert!(!tag_matches_edition_channel("plus-v5.0.0", false));
        assert!(tag_matches_edition_channel("plus-v5.0.0", true));
        assert!(!tag_matches_edition_channel("v4.16.2", true));
    }

    #[test]
    fn test_sha256_compute_parse_and_verify() {
        let sample = b"JSFS v4.16.0 binary verification payload";
        let digest = compute_sha256_hex(sample);
        assert_eq!(digest.len(), 64);
        // Empty NIST vector sanity check
        assert_eq!(
            compute_sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            compute_sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let sums_txt = format!(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  JSFS-windows-x64-setup.exe\n\
             {digest}  jsfs.exe\n\
             {digest}  JSFS-linux-x64.tar.gz\n\
             {digest}  JSFS-macos-arm64-preview.tar.gz\n\
             {digest}  JSFS-macos-x64-preview.tar.gz\n"
        );
        assert_eq!(
            parse_sha256sums(&sums_txt, "jsfs.exe"),
            Some(digest.clone())
        );
        assert_eq!(
            parse_sha256sums(&sums_txt, "JSFS-linux-x64.tar.gz"),
            Some(digest.clone())
        );
        assert_eq!(
            parse_sha256sums(&sums_txt, "JSFS-macos-arm64-preview.tar.gz"),
            Some(digest.clone())
        );
        assert_eq!(
            parse_sha256sums(&sums_txt, "JSFS-macos-x64-preview.tar.gz"),
            Some(digest)
        );
        assert!(verify_sha256_checksum(sample, &sums_txt, "jsfs.exe").is_ok());
        assert!(verify_sha256_checksum(sample, &sums_txt, "JSFS-linux-x64.tar.gz").is_ok());
        assert!(
            verify_sha256_checksum(sample, &sums_txt, "JSFS-macos-arm64-preview.tar.gz").is_ok()
        );
        assert!(verify_sha256_checksum(sample, &sums_txt, "JSFS-macos-x64-preview.tar.gz").is_ok());
        assert!(verify_sha256_checksum(b"tampered", &sums_txt, "jsfs.exe").is_err());
        assert!(verify_sha256_checksum(sample, &sums_txt, "missing.exe").is_err());
    }

    #[test]
    fn test_unix_release_asset_resolution() {
        assert_eq!(
            unix_release_asset_for_edition("linux", "x86_64", false),
            Some("JSFS-linux-x64.tar.gz")
        );
        assert_eq!(
            unix_release_asset_for_edition("macos", "aarch64", false),
            Some("JSFS-macos-arm64-preview.tar.gz")
        );
        assert_eq!(
            unix_release_asset_for_edition("macos", "x86_64", false),
            Some("JSFS-macos-x64-preview.tar.gz")
        );
        assert_eq!(
            unix_release_asset_for_edition("linux", "x86_64", true),
            Some("JSFS-Plus-linux-x64.tar.gz")
        );
        assert_eq!(
            unix_release_asset_for_edition("macos", "aarch64", true),
            Some("JSFS-Plus-macos-arm64-preview.tar.gz")
        );
        assert_eq!(
            unix_release_asset_for_edition("macos", "x86_64", true),
            Some("JSFS-Plus-macos-x64-preview.tar.gz")
        );
        assert_eq!(unix_release_asset_for("freebsd", "x86_64"), None);
    }

    #[test]
    fn test_adaptive_column_width_narrow_vs_wide() {
        let table_w = 780.0_f32;
        let (col_sinta, col_match, col_apc, col_activity, col_action) = if table_w < 880.0 {
            (72.0_f32, 52.0, 126.0, 148.0, 132.0)
        } else {
            (80.0_f32, 62.0, 144.0, 170.0, 146.0)
        };
        assert_eq!(col_sinta, 72.0, "compact: sinta width");
        let fixed_w = col_sinta + col_match + col_apc + col_activity + col_action;
        let col0_w = (table_w - fixed_w).max(220.0);
        assert!(col0_w >= 220.0, "col0 must be at least 220 px on narrow");

        let table_w2 = 1280.0_f32;
        let (col_sinta2, col_match2, col_apc2, col_activity2, col_action2) = if table_w2 < 880.0 {
            (72.0_f32, 52.0, 126.0, 148.0, 132.0)
        } else {
            (80.0_f32, 62.0, 144.0, 170.0, 146.0)
        };
        assert_eq!(col_sinta2, 80.0, "standard: sinta width");
        let fixed_w2 = col_sinta2 + col_match2 + col_apc2 + col_activity2 + col_action2;
        let col0_w2 = (table_w2 - fixed_w2).max(220.0);
        assert!(col0_w2 > 220.0, "col0 must be wide on full-HD");
    }

    #[test]
    fn test_web_release_tag_parsing_and_friendly_403_message() {
        use super::{
            extract_matching_tag_from_feed, extract_tag_from_release_url,
            friendly_rate_limit_message,
        };

        assert_eq!(
            extract_tag_from_release_url(
                "https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/tag/v4.18.0"
            ).as_deref(),
            Some("v4.18.0")
        );
        assert_eq!(
            extract_tag_from_release_url(
                "https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/tag/plus-v5.2.0?foo=1"
            ).as_deref(),
            Some("plus-v5.2.0")
        );

        let atom_sample = r#"
          <feed>
            <entry><link href="https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/tag/v4.18.0"/></entry>
            <entry><link href="https://github.com/BakwanJagungg/JSFS-Journal-Scraper-For-Students-/releases/tag/plus-v5.2.0"/></entry>
          </feed>
        "#;
        assert_eq!(
            extract_matching_tag_from_feed(atom_sample, false).as_deref(),
            Some("v4.18.0")
        );
        assert_eq!(
            extract_matching_tag_from_feed(atom_sample, true).as_deref(),
            Some("plus-v5.2.0")
        );

        let msg_403 = friendly_rate_limit_message(403);
        assert!(msg_403.contains("Buka Rilis"));
        assert!(!msg_403.contains("403"));
    }
}
