use crate::config::{cache_db_path, CACHE_TTL_DAYS, CACHE_VERSION, SQLITE_CACHE_SIZE_KIB};
use crate::error::JsfsError;
use crate::models::JournalRecord;
use crate::scraper::{dedup, ojs_deep::normalize_journal_home_url};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// The one cache connection of the app. It is missing when the database could not be opened.
pub type SharedCache = Arc<Mutex<Option<JournalCache>>>;

/// Run `work` on the blocking pool, so that neither SQLite nor a wait for the lock stalls the async
/// workers. Once started, `work` also finishes when the caller is cancelled. `None` means there is
/// no usable cache.
pub async fn with_cache<T: Send + 'static>(
    cache: &SharedCache,
    work: impl FnOnce(&JournalCache) -> T + Send + 'static,
) -> Option<T> {
    let cache = Arc::clone(cache);
    tokio::task::spawn_blocking(move || cache.lock().ok()?.as_ref().map(work))
        .await
        .ok()
        .flatten()
}

/// Shown on offline results that contain only part of the searched words.
pub const PARTIAL_MATCH_NOTE: &str =
    "Relevansi lebih rendah: hanya sebagian kata kunci yang cocok dengan jurnal ini";

/// How well a journal fits one offline keyword, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum KeywordFit {
    Phrase,
    AllWords,
    MostWords,
    SomeWords,
}

/// One comma-separated offline keyword, such as "sistem informasi".
struct OfflineKeyword {
    words: Vec<String>,
}

/// Addresses under which a journal may be stored for offline use, best first.
fn offline_keys(rec: &JournalRecord) -> Vec<String> {
    let site = if rec.website_url.contains("kemdiktisaintek.go.id") {
        String::new()
    } else {
        normalize_journal_home_url(&rec.website_url)
    };
    let mut keys: Vec<String> = [&site, &rec.sinta_url, &rec.garuda_url]
        .into_iter()
        .filter(|u| u.starts_with("http"))
        .map(|u| JournalCache::normalize_url(u))
        .collect();
    let title = dedup::normalize_title_key(&rec.title);
    if !title.is_empty() {
        keys.push(format!("title:{title}"));
    }
    keys
}

fn split_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

impl OfflineKeyword {
    fn parse(raw: &str) -> Option<Self> {
        let words = split_words(raw);
        (!words.is_empty()).then_some(Self { words })
    }

    /// Words that carry the topic. "jurnal" and "dan" say nothing about it.
    fn topic_words(&self) -> Vec<&str> {
        let topic: Vec<&str> = self
            .words
            .iter()
            .map(String::as_str)
            .filter(|w| {
                !matches!(
                    *w,
                    "dan"
                        | "atau"
                        | "di"
                        | "ke"
                        | "dari"
                        | "untuk"
                        | "pada"
                        | "dalam"
                        | "yang"
                        | "dengan"
                        | "the"
                        | "and"
                        | "or"
                        | "of"
                        | "in"
                        | "for"
                        | "to"
                        | "on"
                        | "a"
                        | "an"
                        | "jurnal"
                        | "journal"
                )
            })
            .collect();
        if topic.is_empty() {
            self.words.iter().map(String::as_str).collect()
        } else {
            topic
        }
    }

    /// `text` is the journal's words joined by single spaces, with a space on both ends.
    fn fit(&self, text: &str) -> Option<KeywordFit> {
        // The last word may carry a suffix ("informasi" in "informasinya"), short words may not.
        let has = |w: &str| {
            if w.chars().count() <= 3 {
                text.contains(&format!(" {w} "))
            } else {
                text.contains(&format!(" {w}"))
            }
        };
        if has(&self.words.join(" ")) {
            return Some(KeywordFit::Phrase);
        }
        let topic = self.topic_words();
        // A single word may sit inside a longer one: "ekonomi" in "perekonomian".
        if let [only] = topic.as_slice() {
            let found = has(only) || (only.chars().count() > 3 && text.contains(only));
            return found.then_some(KeywordFit::AllWords);
        }
        match topic.iter().filter(|w| has(w)).count() {
            0 => None,
            n if n == topic.len() => Some(KeywordFit::AllWords),
            n if n * 2 > topic.len() => Some(KeywordFit::MostWords),
            _ => Some(KeywordFit::SomeWords),
        }
    }
}

/// Pair of HTTP conditional validation headers: (ETag, Last-Modified)
pub type HttpHeaderPair = (Option<String>, Option<String>);

/// Local submission tracking entry per journal (Feature #3).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SubmissionTrack {
    pub journal_key: String,
    pub status: String,
    pub submitted_date: String,
    pub notes: String,
    pub updated_at: String,
}

impl SubmissionTrack {
    pub fn canonical_key(url: &str, title: &str) -> String {
        let norm_url = JournalCache::normalize_url(url);
        if !norm_url.is_empty() && norm_url != "-" {
            norm_url
        } else {
            format!("title::{}", title.trim().to_ascii_lowercase())
        }
    }
}

/// SQLite WAL cache engine with automatic version-bump purging, 14-day TTL, and incomplete bypass.
pub struct JournalCache {
    conn: Connection,
}

impl JournalCache {
    pub fn open_default() -> Result<Self, JsfsError> {
        let path = cache_db_path();
        Self::open_at(&path)
    }

    pub fn open_at(path: &Path) -> Result<Self, JsfsError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        let cache = Self { conn };
        cache.init_schema()?;
        Ok(cache)
    }

    pub fn open_in_memory() -> Result<Self, JsfsError> {
        let conn = Connection::open_in_memory()?;
        let cache = Self { conn };
        cache.init_schema()?;
        Ok(cache)
    }

    fn init_schema(&self) -> Result<(), JsfsError> {
        self.conn
            .execute_batch(&format!("PRAGMA cache_size = -{SQLITE_CACHE_SIZE_KIB};"))?;
        self.conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            CREATE TABLE IF NOT EXISTS journal_cache (
                url TEXT PRIMARY KEY,
                cache_version TEXT NOT NULL,
                fetched_at INTEGER NOT NULL,
                is_incomplete INTEGER NOT NULL DEFAULT 0,
                payload_json TEXT NOT NULL,
                etag TEXT,
                last_modified TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_cache_ver_time
                ON journal_cache(cache_version, fetched_at);
            CREATE TABLE IF NOT EXISTS submission_tracker (
                journal_key TEXT PRIMARY KEY,
                status TEXT NOT NULL,
                submitted_date TEXT NOT NULL DEFAULT '',
                notes TEXT NOT NULL DEFAULT '',
                updated_at TEXT NOT NULL DEFAULT ''
            );
            ",
        )?;

        // Migration guard for preexisting tables lacking etag or last_modified columns
        let has_etag: bool = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('journal_cache') WHERE name = 'etag'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            > 0;
        if !has_etag {
            let _ = self
                .conn
                .execute_batch("ALTER TABLE journal_cache ADD COLUMN etag TEXT;");
        }
        let has_last_mod: bool = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('journal_cache') WHERE name = 'last_modified'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            > 0;
        if !has_last_mod {
            let _ = self
                .conn
                .execute_batch("ALTER TABLE journal_cache ADD COLUMN last_modified TEXT;");
        }

        // Entries written while DOAJ and OpenAlex fees beat the website are read again online.
        // They stay available offline.
        let schema: i64 = self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if schema < 1 {
            self.conn.execute_batch(
                "UPDATE journal_cache SET is_incomplete = 1
                 WHERE payload_json LIKE '%\"apc_evidence\":\"DOAJ%'
                    OR payload_json LIKE '%\"apc_evidence\":\"OpenAlex%';
                 PRAGMA user_version = 1;",
            )?;
        }

        // Auto-purge stale entries from older cache schema versions
        self.purge_stale_versions(CACHE_VERSION)?;
        self.purge_expired()?;
        Ok(())
    }

    /// Entries fetched before this moment are too old to use.
    fn oldest_valid() -> i64 {
        Utc::now().timestamp() - CACHE_TTL_DAYS * 86_400
    }

    pub fn purge_expired(&self) -> Result<usize, JsfsError> {
        Ok(self.conn.execute(
            "DELETE FROM journal_cache WHERE fetched_at < ?1",
            [Self::oldest_valid()],
        )?)
    }

    pub fn purge_stale_versions(&self, expected_version: &str) -> Result<usize, JsfsError> {
        let deleted = self.conn.execute(
            "DELETE FROM journal_cache WHERE cache_version != ?1",
            params![expected_version],
        )?;
        Ok(deleted)
    }

    pub fn normalize_url(url: &str) -> String {
        let mut s = url.trim().trim_end_matches('/').to_lowercase();
        if let Some(stripped) = s.strip_suffix("/index") {
            s = stripped.to_string();
        }
        s
    }

    pub fn get(&self, url: &str) -> Result<Option<JournalRecord>, JsfsError> {
        let key = Self::normalize_url(url);
        if key.is_empty() {
            return Ok(None);
        }
        let cutoff = Self::oldest_valid();
        let row: Option<(String, i64, i64, String)> = self
            .conn
            .query_row(
                "SELECT cache_version, fetched_at, is_incomplete, payload_json
                 FROM journal_cache WHERE url = ?1",
                params![key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;

        match row {
            Some((ver, fetched_at, is_incomplete, payload_json)) => {
                if ver != CACHE_VERSION || fetched_at < cutoff || is_incomplete != 0 {
                    return Ok(None);
                }
                match serde_json::from_str::<JournalRecord>(&payload_json) {
                    Ok(mut rec) => {
                        rec.issn_valid =
                            crate::parser::heuristics::has_valid_issn_pair(&rec.issn, &rec.eissn);
                        Ok(Some(rec))
                    }
                    Err(_) => Ok(None),
                }
            }
            None => Ok(None),
        }
    }

    /// Like `get`, with the accreditation and portal links brought up to date from `portal`, the
    /// record a search just found. The change is stored without renewing the age of the entry.
    pub fn get_with_portal_update(
        &self,
        url: &str,
        portal: &JournalRecord,
    ) -> Result<Option<JournalRecord>, JsfsError> {
        let Some(mut cached) = self.get(url)? else {
            return Ok(None);
        };
        if dedup::adopt_portal_data(&mut cached, portal) {
            self.store_payload(url, &cached);
            // The crawl also stores the journal under its home address.
            let home = normalize_journal_home_url(url);
            if Self::normalize_url(&home) != Self::normalize_url(url) {
                if let Ok(Some(mut twin)) = self.get(&home) {
                    if dedup::adopt_portal_data(&mut twin, portal) {
                        self.store_payload(&home, &twin);
                    }
                }
            }
        }
        Ok(Some(cached))
    }

    /// Replace the stored record only. A failed write must not cost the caller its cache hit.
    fn store_payload(&self, url: &str, record: &JournalRecord) {
        let Ok(json) = serde_json::to_string(record) else {
            return;
        };
        if let Err(e) = self.conn.execute(
            "UPDATE journal_cache SET payload_json = ?1 WHERE url = ?2",
            params![json, Self::normalize_url(url)],
        ) {
            tracing::warn!("cache update failed: {e}");
        }
    }

    pub fn put(&self, url: &str, record: &JournalRecord) -> Result<(), JsfsError> {
        self.put_with_headers(url, record, None, None)
    }

    /// Insert or update cache entry alongside HTTP conditional caching metadata (ETag & Last-Modified).
    pub fn put_with_headers(
        &self,
        url: &str,
        record: &JournalRecord,
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) -> Result<(), JsfsError> {
        let key = Self::normalize_url(url);
        if key.is_empty() {
            return Ok(());
        }
        self.write_row(&key, record, record.is_incomplete, etag, last_modified)
    }

    fn write_row(
        &self,
        key: &str,
        record: &JournalRecord,
        recheck: bool,
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) -> Result<(), JsfsError> {
        let now = Utc::now().timestamp();
        let json = serde_json::to_string(record).unwrap_or_default();
        self.conn.execute(
            "INSERT INTO journal_cache (url, cache_version, fetched_at, is_incomplete, payload_json, etag, last_modified)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(url) DO UPDATE SET
               cache_version = excluded.cache_version,
               fetched_at = excluded.fetched_at,
               is_incomplete = excluded.is_incomplete,
               payload_json = excluded.payload_json,
               etag = COALESCE(excluded.etag, journal_cache.etag),
               last_modified = COALESCE(excluded.last_modified, journal_cache.last_modified)",
            params![
                key,
                CACHE_VERSION,
                now,
                i32::from(recheck),
                json,
                etag,
                last_modified
            ],
        )?;
        Ok(())
    }

    /// Keep a journal that an online search showed, so that an offline search finds it too, whatever
    /// its crawl missed. Such an entry is never a cache hit for `get`, so the next online search
    /// reads the website again. It does not replace a complete entry, nor one that knows the fee
    /// when `record` does not; those only take over the new portal data.
    pub fn put_for_offline(&self, record: &JournalRecord) -> Result<(), JsfsError> {
        for key in offline_keys(record) {
            let stored: Option<(i64, String)> = self
                .conn
                .query_row(
                    "SELECT is_incomplete, payload_json FROM journal_cache WHERE url = ?1",
                    params![key],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let stored = stored.and_then(|(recheck, json)| {
                let old = serde_json::from_str::<JournalRecord>(&json).ok()?;
                Some((recheck != 0, old))
            });
            if let Some((recheck, mut old)) = stored {
                // Two journals can share one address, such as the front page of a campus portal.
                if dedup::issn_conflict(&old, record) {
                    continue;
                }
                let loses_fee =
                    old.apc_category() != "unknown" && record.apc_category() == "unknown";
                if !recheck || loses_fee {
                    if dedup::adopt_portal_data(&mut old, record) {
                        self.store_payload(&key, &old);
                    }
                    return Ok(());
                }
            }
            return self.write_row(&key, record, true, None, None);
        }
        Ok(())
    }

    /// Retrieve stored ETag and Last-Modified headers for conditional re-fetching (304 Not Modified).
    pub fn get_conditional_headers(&self, url: &str) -> Result<Option<HttpHeaderPair>, JsfsError> {
        let key = Self::normalize_url(url);
        if key.is_empty() {
            return Ok(None);
        }
        let row: Option<HttpHeaderPair> = self
            .conn
            .query_row(
                "SELECT etag, last_modified FROM journal_cache WHERE url = ?1",
                params![key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(row)
    }

    /// Update `fetched_at` timestamp when server returns HTTP 304 Not Modified to keep entry fresh.
    pub fn touch_entry(&self, url: &str) -> Result<bool, JsfsError> {
        let key = Self::normalize_url(url);
        if key.is_empty() {
            return Ok(false);
        }
        let now = Utc::now().timestamp();
        let updated = self.conn.execute(
            "UPDATE journal_cache SET fetched_at = ?1 WHERE url = ?2",
            params![now, key],
        )?;
        Ok(updated > 0)
    }

    pub fn clear(&self) -> Result<usize, JsfsError> {
        let count = self.conn.execute("DELETE FROM journal_cache", [])?;
        Ok(count)
    }

    /// Number of journals an offline search can show. A journal stored under both its found address
    /// and its home address counts once.
    pub fn count_searchable(&self) -> Result<usize, JsfsError> {
        let cnt: i64 = self.conn.query_row(
            "SELECT COUNT(DISTINCT lower(trim(json_extract(payload_json, '$.title'))) || '|'
                        || COALESCE(json_extract(payload_json, '$.issn'), ''))
             FROM journal_cache
             WHERE cache_version = ?1 AND fetched_at >= ?2 AND json_valid(payload_json)",
            params![CACHE_VERSION, Self::oldest_valid()],
            |r| r.get(0),
        )?;
        Ok(cnt.max(0) as usize)
    }

    pub fn checkpoint_wal(&self) {
        let _ = self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }

    /// Search local SQLite cache for journals matching `keyword` (Feature #7: Instant Offline Search).
    /// Keywords are separated by commas and a journal needs to fit only one of them, by its phrase
    /// or by more than half of its words. Journals that share fewer words are returned only when
    /// nothing else fits, and then carry `PARTIAL_MATCH_NOTE`.
    /// When `keyword` is empty or whitespace, returns up to `limit` most recently cached journals.
    /// Journals whose website could not be read in full are included and keep their own labels.
    pub fn search_cached_journals(
        &self,
        keyword: &str,
        limit: usize,
    ) -> Result<Vec<JournalRecord>, JsfsError> {
        let max_rows = limit.clamp(1, 2000);
        let wanted: Vec<OfflineKeyword> = keyword
            .split(',')
            .filter_map(OfflineKeyword::parse)
            .collect();

        let mut stmt = self.conn.prepare(
            "SELECT payload_json FROM journal_cache
             WHERE cache_version = ?1 AND fetched_at >= ?2
             ORDER BY is_incomplete, fetched_at DESC
             LIMIT 20000",
        )?;
        let rows = stmt.query_map(params![CACHE_VERSION, Self::oldest_valid()], |r| {
            r.get::<_, String>(0)
        })?;

        let mut matched: Vec<(KeywordFit, JournalRecord)> = Vec::new();
        for payload in rows.flatten() {
            let Ok(rec) = serde_json::from_str::<JournalRecord>(&payload) else {
                continue;
            };
            if wanted.is_empty() {
                matched.push((KeywordFit::Phrase, rec));
                continue;
            }
            let fields = [
                rec.title.as_str(),
                &rec.publisher,
                &rec.subject_area,
                &rec.focus_and_scope,
                &rec.sinta_score,
                rec.quartile.as_deref().unwrap_or_default(),
                &rec.issn,
                &rec.eissn,
            ];
            // The separator keeps a phrase from matching across two fields.
            let text = fields
                .map(|f| format!(" {} ", split_words(f).join(" ")))
                .join("|");
            if let Some(fit) = wanted.iter().filter_map(|k| k.fit(&text)).min() {
                matched.push((fit, rec));
            }
        }

        if matched.iter().any(|(fit, _)| *fit < KeywordFit::SomeWords) {
            matched.retain(|(fit, _)| *fit < KeywordFit::SomeWords);
        } else {
            for (_, rec) in &mut matched {
                rec.data_source_note = if rec.data_source_note.trim().is_empty() {
                    PARTIAL_MATCH_NOTE.to_string()
                } else {
                    format!("{PARTIAL_MATCH_NOTE}. {}", rec.data_source_note)
                };
            }
        }
        // Best fit first, so that the limit cuts the weakest. Within one fit complete entries come
        // first, then the newest, and the first of two entries for one journal wins the merge.
        matched.sort_by_key(|(fit, _)| *fit);

        let mut deduped =
            dedup::deduplicate_and_merge(matched.into_iter().map(|(_, rec)| rec).collect());
        deduped.truncate(max_rows);
        Ok(deduped)
    }

    /// Upsert a submission tracking record for a journal (Feature #3).
    pub fn upsert_submission_track(&self, track: &SubmissionTrack) -> Result<(), JsfsError> {
        if track.journal_key.trim().is_empty() {
            return Ok(());
        }
        let updated_at = if track.updated_at.trim().is_empty() {
            Utc::now().format("%Y-%m-%d %H:%M").to_string()
        } else {
            track.updated_at.clone()
        };
        self.conn.execute(
            "INSERT INTO submission_tracker (journal_key, status, submitted_date, notes, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(journal_key) DO UPDATE SET
               status = excluded.status,
               submitted_date = excluded.submitted_date,
               notes = excluded.notes,
               updated_at = excluded.updated_at",
            params![
                track.journal_key.trim(),
                track.status.trim(),
                track.submitted_date.trim(),
                track.notes.trim(),
                updated_at,
            ],
        )?;
        Ok(())
    }

    /// Retrieve submission tracking record for a single journal key.
    pub fn get_submission_track(
        &self,
        journal_key: &str,
    ) -> Result<Option<SubmissionTrack>, JsfsError> {
        let key = journal_key.trim();
        if key.is_empty() {
            return Ok(None);
        }
        let row = self
            .conn
            .query_row(
                "SELECT journal_key, status, submitted_date, notes, updated_at
                 FROM submission_tracker WHERE journal_key = ?1",
                params![key],
                |r| {
                    Ok(SubmissionTrack {
                        journal_key: r.get(0)?,
                        status: r.get(1)?,
                        submitted_date: r.get(2)?,
                        notes: r.get(3)?,
                        updated_at: r.get(4)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    /// Load all submission tracking records mapped by `journal_key`.
    pub fn load_all_submission_tracks(
        &self,
    ) -> Result<HashMap<String, SubmissionTrack>, JsfsError> {
        let mut stmt = self.conn.prepare(
            "SELECT journal_key, status, submitted_date, notes, updated_at
             FROM submission_tracker",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(SubmissionTrack {
                journal_key: r.get(0)?,
                status: r.get(1)?,
                submitted_date: r.get(2)?,
                notes: r.get(3)?,
                updated_at: r.get(4)?,
            })
        })?;
        let mut map = HashMap::new();
        for item in rows.flatten() {
            map.insert(item.journal_key.clone(), item);
        }
        Ok(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::APC_UNKNOWN;

    fn sample_record(title: &str, incomplete: bool) -> JournalRecord {
        JournalRecord {
            title: title.to_string(),
            website_url: "https://example.ac.id/index.php/jurnal".to_string(),
            apc_status: "Gratis (Rp 0)".to_string(),
            publication_fee_idr: Some(0),
            is_incomplete: incomplete,
            cache_version: CACHE_VERSION.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn test_cache_roundtrip_and_incomplete_bypass() {
        let db = JournalCache::open_in_memory().unwrap();
        let complete = sample_record("Jurnal Lengkap", false);
        db.put(&complete.website_url, &complete).unwrap();
        assert_eq!(db.count_searchable().unwrap(), 1);
        assert!(db.get(&complete.website_url).unwrap().is_some());

        let incomplete = sample_record("Jurnal Timeout", true);
        db.put("https://timeout.ac.id/index.php/j", &incomplete)
            .unwrap();
        // Incomplete records must be bypassed on read
        assert!(db
            .get("https://timeout.ac.id/index.php/j")
            .unwrap()
            .is_none());
        assert_eq!(db.count_searchable().unwrap(), 2);
    }

    #[test]
    fn every_journal_shown_online_is_found_offline() {
        let db = JournalCache::open_in_memory().unwrap();
        let portal_only = |title: &str| JournalRecord {
            title: title.to_string(),
            apc_status: APC_UNKNOWN.to_string(),
            ..Default::default()
        };
        let complete = sample_record("Jurnal Sistem Informasi Lengkap", false);
        db.put(&complete.website_url, &complete).unwrap();
        let mut timeout = portal_only("Jurnal Sistem Informasi Lambat");
        timeout.website_url = "https://lambat.ac.id/index.php/j/issue/archive".to_string();
        timeout.is_incomplete = true;
        let mut insecure = sample_record("Jurnal Sistem Informasi Sertifikat", false);
        insecure.website_url = "https://tls.ac.id/index.php/j".to_string();
        insecure.insecure_tls = true;
        let mut no_site = portal_only("Jurnal Sistem Informasi Tanpa Situs");
        no_site.sinta_url = "https://sinta.test/journals/profile/7".to_string();
        let bare = portal_only("Jurnal Sistem Informasi Polos");
        let shown = [&complete, &timeout, &insecure, &no_site, &bare];
        for rec in shown {
            db.put_for_offline(rec).unwrap();
        }

        let hits = db.search_cached_journals("sistem informasi", 50).unwrap();
        assert_eq!(hits.len(), shown.len(), "{:?}", titles(&hits));
        assert_eq!(hits[0].title, complete.title);
        // Only the journal that was read in full and over a trusted connection skips the crawl.
        assert!(db.get(&complete.website_url).unwrap().is_some());
        assert!(db.get(&timeout.website_url).unwrap().is_none());
        assert!(db
            .get("https://lambat.ac.id/index.php/j")
            .unwrap()
            .is_none());
        assert!(db.get(&insecure.website_url).unwrap().is_none());
    }

    #[test]
    fn old_directory_fees_are_checked_again_but_stay_offline() {
        let db = JournalCache::open_in_memory().unwrap();
        let mut old = sample_record("Jurnal Sistem Informasi", false);
        old.apc_evidence = "DOAJ APC: IDR 800000".to_string();
        db.put(&old.website_url, &old).unwrap();
        db.conn.execute_batch("PRAGMA user_version = 0").unwrap();
        db.init_schema().unwrap();
        assert!(db.get(&old.website_url).unwrap().is_none());
        assert_eq!(db.search_cached_journals("sistem", 5).unwrap().len(), 1);

        // Only once: an entry stored afterwards is a hit even with a DOAJ fee.
        db.put(&old.website_url, &old).unwrap();
        db.init_schema().unwrap();
        assert!(db.get(&old.website_url).unwrap().is_some());
    }

    #[test]
    fn a_failed_crawl_never_erases_what_the_cache_knows() {
        let db = JournalCache::open_in_memory().unwrap();
        let mut good = sample_record("Jurnal Sistem Informasi", false);
        good.issn = "2407-1730".to_string();
        good.sinta_score = "Sinta 4".to_string();
        let mut failed = good.clone();
        failed.apc_status = crate::config::TIMEOUT_APC_LABEL.to_string();
        failed.publication_fee_idr = None;
        failed.is_incomplete = true;
        failed.sinta_score = "Sinta 3".to_string();
        failed.source_portal = "SINTA".to_string();

        // The same rule protects a complete entry and a partial one that knows the fee.
        for complete in [true, false] {
            db.clear().unwrap();
            if complete {
                db.put(&good.website_url, &good).unwrap();
            } else {
                db.put_for_offline(&good).unwrap();
            }
            db.put_for_offline(&failed).unwrap();
            let hits = db.search_cached_journals("sistem informasi", 50).unwrap();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].apc_category(), "free");
            assert_eq!(hits[0].sinta_rank_num(), Some(3));
            assert_eq!(db.get(&good.website_url).unwrap().is_some(), complete);
        }

        // Another journal behind the same address gets an entry of its own.
        let mut neighbour = failed.clone();
        neighbour.title = "Jurnal Sistem Informasi Tetangga".to_string();
        neighbour.issn = "2086-9398".to_string();
        db.put_for_offline(&neighbour).unwrap();
        let hits = db.search_cached_journals("sistem informasi", 50).unwrap();
        assert_eq!(hits.len(), 2);

        // A later full crawl replaces the partial entry.
        db.put(&good.website_url, &good).unwrap();
        assert!(db.get(&good.website_url).unwrap().is_some());
    }

    #[test]
    fn test_cache_ttl_and_version_purge() {
        let db = JournalCache::open_in_memory().unwrap();
        // Inject expired entry (20 days old) and legacy version entry
        let stale_ts = Utc::now().timestamp() - (20 * 86_400);
        let json = serde_json::to_string(&sample_record("Old", false)).unwrap();
        db.conn
            .execute(
                "INSERT INTO journal_cache (url, cache_version, fetched_at, is_incomplete, payload_json)
                 VALUES (?1, ?2, ?3, 0, ?4)",
                params!["https://expired.ac.id", CACHE_VERSION, stale_ts, json],
            )
            .unwrap();
        db.conn
            .execute(
                "INSERT INTO journal_cache (url, cache_version, fetched_at, is_incomplete, payload_json)
                 VALUES (?1, ?2, ?3, 0, ?4)",
                params!["https://legacy.ac.id", "2.4.0", Utc::now().timestamp(), json],
            )
            .unwrap();

        assert!(db.get("https://expired.ac.id").unwrap().is_none());
        assert_eq!(db.count_searchable().unwrap(), 0);
        assert!(db.search_cached_journals("", 50).unwrap().is_empty());
        let purged = db.purge_stale_versions(CACHE_VERSION).unwrap();
        assert_eq!(purged, 1);

        // Opening the database deletes what expired and nothing else.
        let fresh = sample_record("Fresh", false);
        db.put(&fresh.website_url, &fresh).unwrap();
        db.init_schema().unwrap();
        let left: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM journal_cache", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 1);
        assert!(db.get(&fresh.website_url).unwrap().is_some());
    }

    #[test]
    fn test_search_cached_journals_and_submission_tracker() {
        let db = JournalCache::open_in_memory().unwrap();
        let mut r1 = sample_record("Jurnal Rekayasa Perangkat Lunak", false);
        r1.website_url = "https://rpl.ac.id/index.php/jurnal".to_string();
        r1.focus_and_scope = "Software engineering, machine learning, web application".to_string();
        db.put(&r1.website_url, &r1).unwrap();

        let mut r2 = sample_record("Jurnal Agribisnis Pangan", false);
        r2.website_url = "https://agro.ac.id/index.php/j".to_string();
        r2.focus_and_scope = "Pertanian organik dan ketahanan pangan".to_string();
        db.put(&r2.website_url, &r2).unwrap();

        let hits = db.search_cached_journals("machine learning", 50).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Jurnal Rekayasa Perangkat Lunak");

        let key = SubmissionTrack::canonical_key(&r1.website_url, &r1.title);
        let track = SubmissionTrack {
            journal_key: key.clone(),
            status: "Under Review".to_string(),
            submitted_date: "2026-04-10".to_string(),
            notes: "Menunggu komentar reviewer 1".to_string(),
            updated_at: String::new(),
        };
        db.upsert_submission_track(&track).unwrap();
        let loaded = db.get_submission_track(&key).unwrap().unwrap();
        assert_eq!(loaded.status, "Under Review");
        assert_eq!(loaded.submitted_date, "2026-04-10");
        assert_eq!(db.load_all_submission_tracks().unwrap().len(), 1);
    }

    fn db_with(journals: &[(&str, &str)]) -> JournalCache {
        let db = JournalCache::open_in_memory().unwrap();
        for (i, (title, scope)) in journals.iter().enumerate() {
            let mut rec = sample_record(title, false);
            rec.website_url = format!("https://j{i}.ac.id/index.php/j");
            rec.focus_and_scope = scope.to_string();
            db.put(&rec.website_url, &rec).unwrap();
        }
        db
    }

    fn titles(rows: &[JournalRecord]) -> Vec<&str> {
        rows.iter().map(|r| r.title.as_str()).collect()
    }

    #[test]
    fn offline_phrase_is_not_flooded_by_journals_with_one_of_its_words() {
        let db = db_with(&[
            ("Jurnal Sistem Informasi Bisnis", "Tata kelola TI"),
            ("Jurnal Teknologi", "Informasi publik dan sistem pakar"),
            ("Jurnal Sistem Pernapasan", "Kedokteran paru"),
            ("Jurnal Sistem Hukum", "Hukum pidana"),
            ("Jurnal Ekosistem Laut", "Biologi dan informasi kelautan"),
        ]);
        let hits = db.search_cached_journals("sistem informasi", 50).unwrap();
        assert_eq!(
            titles(&hits),
            ["Jurnal Sistem Informasi Bisnis", "Jurnal Teknologi"]
        );
        assert!(hits.iter().all(|r| r.data_source_note.is_empty()));
        // The limit drops the weaker match, not the phrase, whichever was cached last.
        let top = db.search_cached_journals("sistem informasi", 1).unwrap();
        assert_eq!(titles(&top), ["Jurnal Sistem Informasi Bisnis"]);
    }

    #[test]
    fn offline_partial_matches_appear_only_when_nothing_else_fits_and_are_marked() {
        let db = db_with(&[
            ("Jurnal Sistem Pernapasan", "Kedokteran paru"),
            ("Jurnal Agribisnis", "Pertanian"),
        ]);
        let hits = db.search_cached_journals("sistem informasi", 50).unwrap();
        assert_eq!(titles(&hits), ["Jurnal Sistem Pernapasan"]);
        assert!(hits[0].data_source_note.contains(PARTIAL_MATCH_NOTE));
        // A full match for another keyword is enough to leave the partial ones out.
        let hits = db
            .search_cached_journals("sistem informasi, agribisnis", 50)
            .unwrap();
        assert_eq!(titles(&hits), ["Jurnal Agribisnis"]);
    }

    #[test]
    fn offline_keyword_fit() {
        for (keyword, text, expected) in [
            (
                "sistem informasi",
                "sistem informasi",
                Some(KeywordFit::Phrase),
            ),
            (
                "hukum dan ekonomi",
                "ekonomi hukum",
                Some(KeywordFit::AllWords),
            ),
            (
                "jurnal pendidikan",
                "media pendidikan",
                Some(KeywordFit::AllWords),
            ),
            (
                "sistem informasi akuntansi",
                "akuntansi dan sistem",
                Some(KeywordFit::MostWords),
            ),
            (
                "sistem informasi akuntansi",
                "sistem saraf",
                Some(KeywordFit::SomeWords),
            ),
            ("ekonomi", "perekonomian daerah", Some(KeywordFit::AllWords)),
            ("ai", "pertanian sebagai usaha", None),
            ("2442-1234", "2442 1234", Some(KeywordFit::Phrase)),
            ("sinta 2", "sinta 4", Some(KeywordFit::SomeWords)),
        ] {
            let fit = OfflineKeyword::parse(keyword)
                .unwrap()
                .fit(&format!(" {text} "));
            assert_eq!(fit, expected, "{keyword} in {text}");
        }
    }

    #[test]
    fn new_portal_rank_replaces_the_cached_one_without_renewing_the_entry() {
        let db = JournalCache::open_in_memory().unwrap();
        let home = "https://example.ac.id/index.php/jurnal";
        let about = "https://example.ac.id/index.php/jurnal/about";
        let mut old = sample_record("Jurnal Naik Peringkat", false);
        old.sinta_score = "Sinta 3".to_string();
        db.put(home, &old).unwrap();
        db.put(about, &old).unwrap();
        let fetched_at = Utc::now().timestamp() - 5 * 86_400;
        db.conn
            .execute("UPDATE journal_cache SET fetched_at = ?1", [fetched_at])
            .unwrap();

        let mut portal = old.clone();
        portal.sinta_score = "S2".to_string();
        portal.source_portal = "SINTA".to_string();
        let hit = db.get_with_portal_update(about, &portal).unwrap().unwrap();
        assert_eq!(hit.sinta_rank_num(), Some(2));
        for url in [home, about] {
            let stored = db.get(url).unwrap().unwrap();
            assert_eq!(stored.sinta_rank_num(), Some(2), "{url}");
            assert_eq!(stored.publication_fee_idr, Some(0));
        }
        let ages: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM journal_cache WHERE fetched_at = ?1",
                [fetched_at],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(ages, 2);

        // A portal without a rank, or a different journal on that address, changes nothing.
        portal.sinta_score = "-".to_string();
        let hit = db.get_with_portal_update(home, &portal).unwrap().unwrap();
        assert_eq!(hit.sinta_rank_num(), Some(2));
        old.issn = "2407-1730".to_string();
        db.put(home, &old).unwrap();
        portal.issn = "2086-9398".to_string();
        portal.sinta_score = "S1".to_string();
        let hit = db.get_with_portal_update(home, &portal).unwrap().unwrap();
        assert_eq!(hit.sinta_rank_num(), Some(3));
    }

    #[test]
    fn garuda_rank_never_replaces_a_sinta_rank() {
        let db = JournalCache::open_in_memory().unwrap();
        let url = "https://example.ac.id/index.php/jurnal";
        let row = |source: &str, rank: &str| {
            let mut rec = sample_record("Jurnal Sumber Peringkat", false);
            rec.source_portal = source.to_string();
            rec.sinta_score = rank.to_string();
            rec
        };
        let update = |source: &str, rank: &str| {
            db.get_with_portal_update(url, &row(source, rank)).unwrap();
            db.get(url).unwrap().unwrap().sinta_rank_num()
        };

        db.put(url, &row("SINTA", "S2")).unwrap();
        assert_eq!(update("Garuda", "S3"), Some(2));
        assert_eq!(update("SINTA", "S1"), Some(1));

        db.put(url, &row("Garuda", "-")).unwrap();
        assert_eq!(update("Garuda", "S4"), Some(4));
        assert_eq!(update("Garuda", "S3"), Some(3));
        // SINTA confirms the same rank: from now on it is a SINTA rank.
        assert_eq!(update("SINTA", "S3"), Some(3));
        assert_eq!(update("Garuda", "S5"), Some(3));
    }

    #[test]
    fn test_conditional_caching_and_touch() {
        let db = JournalCache::open_in_memory().unwrap();
        let rec = sample_record("Jurnal Sistem Cerdas", false);
        let url = "https://cerdas.ac.id/index.php/jsc";
        db.put_with_headers(
            url,
            &rec,
            Some("\"etag-12345\""),
            Some("Wed, 21 Oct 2026 07:28:00 GMT"),
        )
        .unwrap();

        let headers = db.get_conditional_headers(url).unwrap().unwrap();
        assert_eq!(headers.0.as_deref(), Some("\"etag-12345\""));
        assert_eq!(headers.1.as_deref(), Some("Wed, 21 Oct 2026 07:28:00 GMT"));

        assert!(db.touch_entry(url).unwrap());
        assert!(!db.touch_entry("https://unknown.ac.id").unwrap());
    }

    #[test]
    fn journal_stored_under_two_addresses_counts_once() {
        let db = JournalCache::open_in_memory().unwrap();
        let rec = sample_record("Jurnal Dua Alamat", false);
        db.put("https://example.ac.id/index.php/jurnal/about", &rec)
            .unwrap();
        db.put("https://example.ac.id/index.php/jurnal", &rec)
            .unwrap();
        // The same title with another ISSN is another journal.
        let mut other = rec.clone();
        other.issn = "2407-1730".to_string();
        db.put("https://lain.ac.id/index.php/jurnal", &other)
            .unwrap();
        // A broken row is not a journal and must not break the count.
        db.conn
            .execute(
                "INSERT INTO journal_cache (url, cache_version, fetched_at, payload_json)
                 VALUES ('rusak', ?1, ?2, '')",
                params![CACHE_VERSION, Utc::now().timestamp()],
            )
            .unwrap();
        assert_eq!(db.count_searchable().unwrap(), 2);
    }

    #[test]
    fn busy_cache_never_stalls_the_async_workers() {
        let shared: SharedCache =
            Arc::new(Mutex::new(Some(JournalCache::open_in_memory().unwrap())));
        // One worker only: a single blocking lock would stop every other task.
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (locked_tx, locked_rx) = std::sync::mpsc::channel();
            let (free_tx, free_rx) = std::sync::mpsc::channel::<()>();
            let holder = Arc::clone(&shared);
            let hold = std::thread::spawn(move || {
                let _guard = holder.lock().unwrap();
                locked_tx.send(()).unwrap();
                free_rx.recv().unwrap();
            });
            locked_rx.recv().unwrap();

            let mut writes = tokio::task::JoinSet::new();
            for n in 0..40 {
                let shared = Arc::clone(&shared);
                writes.spawn(async move {
                    let mut rec = sample_record(&format!("Jurnal {n}"), false);
                    rec.website_url = format!("https://j{n}.ac.id/index.php/j");
                    with_cache(&shared, move |db| db.put_for_offline(&rec)).await
                });
            }
            // These steps run on the only worker while every write waits for the lock.
            for _ in 0..20 {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
            assert!(writes.try_join_next().is_none());
            free_tx.send(()).unwrap();
            while let Some(done) = writes.join_next().await {
                assert!(matches!(done.unwrap(), Some(Ok(()))));
            }
            hold.join().unwrap();
            let count = with_cache(&shared, |db| db.count_searchable().unwrap()).await;
            assert_eq!(count, Some(40));

            *shared.lock().unwrap() = None;
            assert_eq!(with_cache(&shared, |_| ()).await, None);
        });
    }
}
