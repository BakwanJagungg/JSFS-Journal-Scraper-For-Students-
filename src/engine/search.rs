//! 4-Phase Async Search Pipeline (`start_search` & `stop_search`) implementing Filter-Before-Deep,
//! Semaphore(32) concurrent OJS crawl, incremental auto-save every 50 journals, and instant cancel.

use crate::ai::{cloud, ollama};
use crate::cache::{with_cache, PARTIAL_MATCH_NOTE};
use crate::config::{
    effective_max_workers, APC_UNKNOWN, AUTOSAVE_INTERVAL_ITEMS, NOT_CHECKED_APC_LABEL,
    OJS_MAX_PER_HOST,
};
use crate::engine::{EngineEvent, EngineState, EventSink};
use crate::error::JsfsError;
use crate::exporter;
use crate::models::{
    search_summary, JournalRecord, ManuscriptMeta, ProgressEvent, SearchParams, UiJournalItem,
};
use crate::parser::{doc_matcher, month};
use crate::scraper::{dedup, garuda, international, ojs_deep, sinta, DomainBreaker, PortalHealth};
use chrono::{Datelike, Local};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::task::Poll;
use std::time::Instant;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

pub const STANDARD_PORTAL_POOL_CAP: usize = 1500;
/// Nilai batas kandidat portal Plus ini wajib diverifikasi lewat prosedur
/// `docs/RAM_MEASUREMENT.md` sebelum dipromosikan ke rilis stabil.
pub const PLUS_PORTAL_POOL_CAP: usize = 3000;

/// Compute the portal candidate pool target based on user target count and edition cap.
pub fn pool_target_for(target: usize, plus: bool) -> usize {
    let cap = if plus {
        PLUS_PORTAL_POOL_CAP
    } else {
        STANDARD_PORTAL_POOL_CAP
    };
    target.saturating_mul(2).clamp(40, cap)
}

/// Portal candidates each keyword collects. The keywords share one pool, with half as much again
/// for their overlap. A narrow SINTA filter throws most rows away, so it widens every share.
/// A single keyword always gets the whole pool.
pub fn keyword_pool_target(pool_target: usize, keywords: usize, sinta_ranks: usize) -> usize {
    let ranks = if sinta_ranks == 0 { 6 } else { sinta_ranks };
    (pool_target * 9)
        .div_ceil(keywords.max(1) * ranks)
        .clamp(40, pool_target.max(40))
}

/// Run `fut` until it finishes or `flag` is raised. The flag is read before every poll, so no step
/// of `fut` runs after a stop, and dropping it aborts its open requests.
async fn until_cancelled<F: std::future::Future>(flag: &AtomicBool, fut: F) -> Option<F::Output> {
    let mut fut = std::pin::pin!(fut);
    let mut tick = tokio::time::interval(std::time::Duration::from_millis(50));
    std::future::poll_fn(|cx| {
        while tick.poll_tick(cx).is_ready() {}
        if flag.load(Ordering::Relaxed) {
            return Poll::Ready(None);
        }
        fut.as_mut().poll(cx).map(Some)
    })
    .await
}

/// A stopped search must not present an unread journal as checked. Portal data is kept.
fn mark_not_checked(mut rec: JournalRecord) -> JournalRecord {
    if rec.apc_status.is_empty() || rec.apc_status == APC_UNKNOWN {
        rec.apc_status = NOT_CHECKED_APC_LABEL.to_string();
    }
    rec.server_status = "Belum Diperiksa (Dihentikan)".to_string();
    rec.is_incomplete = true;
    rec
}

/// The crawl slots shared by all journals on the host of `url`; `None` when it has no host.
fn host_slot(slots: &mut HashMap<String, Arc<Semaphore>>, url: &str) -> Option<Arc<Semaphore>> {
    let host = DomainBreaker::host_key(url)?;
    let slot = slots
        .entry(host)
        .or_insert_with(|| Arc::new(Semaphore::new(OJS_MAX_PER_HOST)));
    Some(slot.clone())
}

pub struct StartSearchResp {
    pub ok: bool,
    pub message: String,
}

fn emit_log(sink: &EventSink, msg: impl Into<String>) {
    sink.send(EngineEvent::LogLine(msg.into()));
}

fn compute_kpi(items: &[JournalRecord]) -> (usize, usize, usize, usize) {
    let cur_m = Local::now().month() as u8;
    let near = [cur_m, (cur_m % 12) + 1, ((cur_m + 1) % 12) + 1];
    let total = items.len();
    let free = items.iter().filter(|r| r.apc_category() == "free").count();
    let paid = items.iter().filter(|r| r.apc_category() == "paid").count();
    let fast = items
        .iter()
        .filter(|r| r.publish_month_nums.iter().any(|m| near.contains(m)))
        .count();
    (total, free, paid, fast)
}

#[allow(clippy::too_many_arguments)]
fn emit_progress(
    sink: &EventSink,
    phase: &str,
    current: usize,
    total: usize,
    current_item: &str,
    status_text: &str,
    started_at: Instant,
    kpi: (usize, usize, usize, usize),
) {
    let elapsed = started_at.elapsed().as_secs_f64();
    let percent = if total > 0 {
        ((current as f64 / total as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let rate = if elapsed > 0.2 && current > 0 {
        current as f64 / elapsed
    } else {
        0.0
    };
    let eta_seconds = if total > current && rate > 0.05 {
        Some(((total - current) as f64 / rate).ceil() as u64)
    } else {
        None
    };

    sink.send(EngineEvent::Progress(ProgressEvent {
        phase: phase.to_string(),
        current,
        total,
        percent,
        current_item: current_item.to_string(),
        eta_seconds,
        status_text: status_text.to_string(),
        rate_per_sec: rate,
        elapsed_seconds: elapsed,
        kpi_total: kpi.0,
        kpi_free: kpi.1,
        kpi_paid: kpi.2,
        kpi_fast: kpi.3,
    }));
}

pub fn next_issue_distance(months: &[u8], current_month: u8) -> u8 {
    months
        .iter()
        .filter(|&&m| (1..=12).contains(&m))
        .map(|&m| {
            if m >= current_month {
                m - current_month
            } else {
                (12 - current_month) + m
            }
        })
        .min()
        .unwrap_or(99)
}

/// Merge the portal rows, drop those outside the accreditation filter and keep the `cap` most
/// relevant. The rows arrive in the order the portals answered, so they are put in a fixed order
/// first: merging keeps the first value of most fields and SINTA is the authority on ranks.
fn select_candidates(
    mut raw: Vec<JournalRecord>,
    keywords: &[String],
    manuscript: Option<&ManuscriptMeta>,
    cap: usize,
    keep: impl Fn(&JournalRecord) -> bool,
) -> Vec<JournalRecord> {
    raw.sort_by_cached_key(|r| {
        let portal = ["SINTA", "Garuda", "DOAJ", "OpenAlex"]
            .iter()
            .position(|p| r.source_portal.contains(p))
            .unwrap_or(usize::MAX);
        (portal, serde_json::to_string(r).unwrap_or_default())
    });
    let mut scored: Vec<(f64, JournalRecord)> = dedup::deduplicate_and_merge(raw)
        .into_iter()
        .filter(keep)
        .map(|r| {
            (
                doc_matcher::compute_match_score(&r, keywords, manuscript).0,
                r,
            )
        })
        .collect();
    // Stable, so equal scores stay in the fixed order from above.
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.truncate(cap);
    scored.into_iter().map(|(_, r)| r).collect()
}

/// Put crawled journals, which finish in any order, back in candidate order. The final sort is
/// stable, so this decides between journals with equal score and cost.
fn in_candidate_order(ranks: Vec<usize>, records: Vec<JournalRecord>) -> Vec<JournalRecord> {
    debug_assert_eq!(ranks.len(), records.len());
    let mut ranked: Vec<_> = ranks.into_iter().zip(records).collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().map(|(_, rec)| rec).collect()
}

fn filter_accreditation_tier(
    rec: &JournalRecord,
    allowed_ranks: &[u8],
    include_non_sinta_garuda: bool,
    allowed_quartiles: &[String],
    filter_quartiles: bool,
) -> bool {
    // Picking some SINTA ranks, not all and not none, is strict: an international journal needs
    // one of those ranks too.
    let sinta_limited =
        !allowed_ranks.is_empty() && !(1..=6).all(|rank| allowed_ranks.contains(&rank));
    if sinta_limited {
        match rec.sinta_rank_num() {
            Some(r) if !allowed_ranks.contains(&r) => return false,
            None if rec.is_international => return false,
            _ => {}
        }
    }
    if rec.is_international {
        if (!filter_quartiles && allowed_quartiles.is_empty())
            || (rec.quartile.is_none() && allowed_quartiles.len() >= 4)
        {
            return true;
        }
        return rec.quartile.as_deref().is_some_and(|q| {
            allowed_quartiles
                .iter()
                .any(|aq| aq.eq_ignore_ascii_case(q))
        });
    }
    if allowed_ranks.is_empty() {
        return true;
    }
    match rec.sinta_rank_num() {
        Some(r) => allowed_ranks.contains(&r),
        None => include_non_sinta_garuda,
    }
}

/// A journal known only to OpenAlex, DOAJ or Crossref keeps their data. One that SINTA or Garuda
/// also lists has a local website worth reading.
fn needs_crawl(rec: &JournalRecord) -> bool {
    !rec.is_international
        || rec.sinta_rank_num().is_some()
        || !rec.garuda_url.is_empty()
        || !rec.sinta_url.is_empty()
}

fn filter_apc_tier(rec: &JournalRecord, params: &SearchParams) -> bool {
    match rec.apc_category() {
        "free" => params.min_rp <= 0 && params.max_rp >= 0,
        "unknown" => !params.only_free && params.include_na,
        "paid" => {
            if params.only_free {
                return false;
            }
            let idr = rec.publication_fee_idr.unwrap_or(i64::MAX);
            idr >= params.min_rp && idr <= params.max_rp
        }
        _ => false,
    }
}

/// Strict post-crawl & post-AI filter gate enforcing `sinta`, `quartiles`, `include_non_sinta_garuda`,
/// `exclude_dormant`, `only_free`, `min_rp..=max_rp`, `include_na`, publish months, and turnaround/deadline (Feature #8).
pub fn apply_strict_filters(records: &mut Vec<JournalRecord>, params: &SearchParams) {
    let allowed_ranks = params.normalized_sinta_ranks();
    let allowed_quartiles = params.normalized_quartiles();
    let selected_months = params.normalized_months();
    let cur_month = Local::now().month() as u8;
    let deadline_window: Option<(Vec<u8>, u16)> = params
        .target_deadline_month
        .filter(|&m| (1..=12).contains(&m))
        .map(|target_m| {
            let mut valid_months = Vec::new();
            let mut m = cur_month;
            let mut steps = 0u16;
            loop {
                valid_months.push(m);
                steps += 1;
                if m == target_m || steps >= 12 {
                    break;
                }
                m = (m % 12) + 1;
            }
            (valid_months, steps * 4)
        });

    records.retain(|r| {
        let ok_turnaround = match params.max_turnaround_weeks.filter(|&w| w > 0) {
            Some(max_w) => match r.turnaround_weeks {
                Some(w) => w <= max_w,
                None => params.include_unknown,
            },
            None => true,
        };
        let ok_deadline = match &deadline_window {
            Some((window_months, max_weeks_until_deadline)) => {
                let month_ok = month::lolos_filter_bulan(
                    &r.publish_month_nums,
                    window_months,
                    params.include_unknown,
                );
                let turnaround_ok = r
                    .turnaround_weeks
                    .is_none_or(|w| w <= *max_weeks_until_deadline);
                month_ok && turnaround_ok
            }
            None => true,
        };

        filter_accreditation_tier(
            r,
            &allowed_ranks,
            params.include_non_sinta_garuda,
            &allowed_quartiles,
            params.filter_quartiles,
        ) && (!params.exclude_dormant || !r.is_dormant)
            && (!params.only_open_submission || r.submission_open == Some(true))
            && month::lolos_filter_bulan(
                &r.publish_month_nums,
                &selected_months,
                params.include_unknown,
            )
            && filter_apc_tier(r, params)
            && ok_turnaround
            && ok_deadline
    });
}

pub fn start_search(
    engine: Arc<EngineState>,
    sink: EventSink,
    params: SearchParams,
) -> Result<StartSearchResp, JsfsError> {
    if engine.is_running.load(Ordering::SeqCst) {
        return Ok(StartSearchResp {
            ok: false,
            message: "Pencarian sedang berjalan.".to_string(),
        });
    }

    let keywords = params.normalized_keywords();
    if keywords.is_empty() {
        return Err(JsfsError::InvalidInput(
            "Kata kunci pencarian wajib diisi.".to_string(),
        ));
    }

    engine.cancel_flag.store(false, Ordering::SeqCst);
    engine.is_running.store(true, Ordering::SeqCst);

    let client = engine.http_client.clone();
    let ai_client = engine.ai_client.clone();
    let cache = engine.cache.clone();
    let cancel_flag = engine.cancel_flag.clone();
    let is_running = engine.is_running.clone();
    let current_results = engine.current_results.clone();
    let last_excel_path = engine.last_excel_path.clone();
    let manuscript_guard = engine.manuscript.clone();
    let matcher_cfg_guard = engine.matcher_config.clone();
    let app = sink;
    let breaker = engine.breaker.clone();
    breaker.start_search();

    engine.runtime.spawn(async move {
        let started_at = Instant::now();
        let target = params.effective_target();
        let sinta_ranks = params.normalized_sinta_ranks();
        let allowed_quartiles = params.normalized_quartiles();
        let kw_label = keywords.join(", ");

        {
            let mut res_w = current_results.write().await;
            res_w.clear();
            let mut ex_w = last_excel_path.write().await;
            *ex_w = None;
        }

        let enriched_list: Vec<JournalRecord> = if params.offline_mode {
            emit_log(
                &app,
                format!("⚡ Mode Offline Aktif: Mencari '{kw_label}' langsung dari cache SQLite lokal (<50 ms)..."),
            );
            let wanted = kw_label.clone();
            let mut cached_rows = with_cache(&cache, move |db| {
                db.search_cached_journals(&wanted, 2000).unwrap_or_default()
            })
            .await
            .unwrap_or_default();
            // Before the cap, so that it does not cut journals the filter would keep.
            cached_rows.retain(|r| {
                filter_accreditation_tier(
                    r,
                    &sinta_ranks,
                    params.include_non_sinta_garuda,
                    &allowed_quartiles,
                    params.filter_quartiles,
                )
            });
            cached_rows.truncate((target * 3).clamp(60, 2000));
            let total_cached = cached_rows.len();
            if cached_rows
                .iter()
                .any(|r| r.data_source_note.contains(PARTIAL_MATCH_NOTE))
            {
                emit_log(
                    &app,
                    format!("⚠️ Tidak ada jurnal di cache yang cocok penuh dengan '{kw_label}'. Yang ditampilkan hanya cocok sebagian (relevansi lebih rendah)."),
                );
            }
            let mut out = Vec::with_capacity(total_cached);
            let mut batch = Vec::with_capacity(total_cached);
            let ms_ref = manuscript_guard.read().await;
            for mut rec in cached_rows {
                if params.match_enabled {
                    let (sc, lbl, rsn) =
                        doc_matcher::compute_match_score(&rec, &keywords, ms_ref.as_ref());
                    rec.match_score = sc;
                    rec.match_label = lbl;
                    rec.match_reasons = rsn;
                }
                rec.apply_display_currency(params.display_currency, params.usd_to_idr);
                batch.push(UiJournalItem::from(&rec));
                out.push(rec);
            }
            drop(ms_ref);
            if !batch.is_empty() {
                app.send(EngineEvent::ResultBatch(batch));
            }
            let kpi = compute_kpi(&out);
            emit_progress(
                &app,
                "fase2_deep",
                total_cached,
                total_cached.max(1),
                &format!("{total_cached} jurnal dari cache lokal"),
                &format!("Mode Offline: {total_cached} jurnal dimuat dari cache SQLite."),
                started_at,
                kpi,
            );
            out
        } else {
            emit_log(
                &app,
                format!("Fase 1: Menjelajahi portal untuk '{kw_label}' (Target: {target} jurnal)..."),
            );
            emit_progress(
                &app,
                "fase1_portal",
                0,
                0,
                &format!("Menghubungi SINTA & Garuda untuk '{kw_label}'..."),
                "Menjelajahi halaman portal SINTA & Garuda...",
                started_at,
                (0, 0, 0, 0),
            );

            // PHASE 1: Portal Scraping (Garuda + SINTA concurrent per keyword)
            let pool_target = pool_target_for(target, cfg!(feature = "plus"));
            let kw_pool = keyword_pool_target(pool_target, keywords.len(), sinta_ranks.len());
            let mut raw_candidates: Vec<JournalRecord> = Vec::new();
            let mut portal_tasks = JoinSet::new();

            for kw in &keywords {
                if params.garuda {
                    let c = client.clone();
                    let br = breaker.clone();
                    let kw_c = kw.clone();
                    let sr = sinta_ranks.clone();
                    let cf = cancel_flag.clone();
                    let app_c = app.clone();
                    portal_tasks.spawn(async move {
                        let app_cb = app_c.clone();
                        let (rows, health) = garuda::scrape_garuda(
                            &c,
                            br,
                            &kw_c,
                            &sr,
                            kw_pool,
                            cf,
                            move |d, t, msg| {
                                emit_progress(
                                    &app_cb,
                                    "fase1_portal",
                                    d,
                                    t,
                                    msg,
                                    "Menjelajahi Portal Garuda...",
                                    started_at,
                                    (0, 0, 0, 0),
                                );
                            },
                        )
                        .await;
                        match health {
                            PortalHealth::Cloudflare => emit_log(
                                &app_c,
                                "⚠️ Garuda membatasi akses HTTP paralel (Cloudflare); hasil SINTA/Internasional tetap diproses.",
                            ),
                            PortalHealth::StructureChanged => emit_log(
                                &app_c,
                                "⚠️ Struktur halaman Garuda tampaknya berubah (0 baris pada halaman pertama). Hasil mungkin tidak lengkap, cek manual di situs Garuda.",
                            ),
                            PortalHealth::HttpError(c) => emit_log(
                                &app_c,
                                format!("⚠️ Garuda membalas HTTP {c}."),
                            ),
                            PortalHealth::Unreachable => emit_log(
                                &app_c,
                                "⚠️ Portal Garuda tidak dapat dijangkau (timeout/jaringan). Hasil SINTA/Internasional tetap diproses.",
                            ),
                            PortalHealth::Ok => {}
                        }
                        rows
                    });
                }
                if params.sinta_src {
                    let c = client.clone();
                    let br = breaker.clone();
                    let kw_c = kw.clone();
                    let sr = sinta_ranks.clone();
                    let cf = cancel_flag.clone();
                    let app_c = app.clone();
                    portal_tasks.spawn(async move {
                        let app_cb = app_c.clone();
                        let (rows, health) =
                            sinta::scrape_sinta(&c, br, &kw_c, &sr, kw_pool, cf, move |d, t, msg| {
                                emit_progress(
                                    &app_cb,
                                    "fase1_portal",
                                    d,
                                    t,
                                    msg,
                                    "Menjelajahi Portal SINTA...",
                                    started_at,
                                    (0, 0, 0, 0),
                                );
                            })
                            .await;
                        match health {
                            PortalHealth::Cloudflare => emit_log(
                                &app_c,
                                "⚠️ SINTA membatasi akses HTTP paralel (Cloudflare); hasil Garuda/Internasional tetap diproses.",
                            ),
                            PortalHealth::StructureChanged => emit_log(
                                &app_c,
                                "⚠️ Struktur halaman SINTA tampaknya berubah (0 baris pada halaman pertama). Hasil mungkin tidak lengkap, cek manual di situs SINTA.",
                            ),
                            PortalHealth::HttpError(c) => emit_log(
                                &app_c,
                                format!("⚠️ SINTA membalas HTTP {c}."),
                            ),
                            PortalHealth::Unreachable => emit_log(
                                &app_c,
                                "⚠️ Portal SINTA tidak dapat dijangkau (timeout/jaringan). Hasil Garuda/Internasional tetap diproses.",
                            ),
                            PortalHealth::Ok => {}
                        }
                        rows
                    });
                }
                if params.openalex {
                    let c = client.clone();
                    let kw_c = kw.clone();
                    let cf = cancel_flag.clone();
                    let app_c = app.clone();
                    let rate = params.usd_to_idr;
                    portal_tasks.spawn(async move {
                        international::scrape_openalex(&c, &kw_c, rate, cf, |d, t, msg| {
                            emit_progress(
                                &app_c,
                                "fase1_portal",
                                d,
                                t,
                                msg,
                                "Mengakses OpenAlex Q1–Q4 API...",
                                started_at,
                                (0, 0, 0, 0),
                            );
                        })
                        .await
                    });
                }
                if params.doaj {
                    let c = client.clone();
                    let kw_c = kw.clone();
                    let cf = cancel_flag.clone();
                    let app_c = app.clone();
                    let rate = params.usd_to_idr;
                    portal_tasks.spawn(async move {
                        international::scrape_doaj(&c, &kw_c, rate, cf, |d, t, msg| {
                            emit_progress(
                                &app_c,
                                "fase1_portal",
                                d,
                                t,
                                msg,
                                "Mengakses DOAJ Diamond OA API...",
                                started_at,
                                (0, 0, 0, 0),
                            );
                        })
                        .await
                    });
                }
                if params.openalex || params.doaj {
                    let c = client.clone();
                    let kw_c = kw.clone();
                    let cf = cancel_flag.clone();
                    let app_c = app.clone();
                    portal_tasks.spawn(async move {
                        international::scrape_crossref(&c, &kw_c, cf, |d, t, msg| {
                            emit_progress(
                                &app_c,
                                "fase1_portal",
                                d,
                                t,
                                msg,
                                "Mengakses Crossref Journals API...",
                                started_at,
                                (0, 0, 0, 0),
                            );
                        })
                        .await
                    });
                }
            }

            // On stop the set is dropped with this scope, which aborts the portal requests.
            until_cancelled(&cancel_flag, async {
                while let Some(joined) = portal_tasks.join_next().await {
                    if let Ok(rows) = joined {
                        raw_candidates.extend(rows);
                    }
                }
            })
            .await;

            // Filter-Before-Deep on SINTA / Q1-Q4 tiers, then keep the most relevant candidates
            let deep_cap = (target * 2).clamp(40, 1200);
            let mut deep_pool = {
                let ms_ref = manuscript_guard.read().await;
                select_candidates(
                    raw_candidates,
                    &keywords,
                    ms_ref.as_ref().filter(|_| params.match_enabled),
                    deep_cap,
                    |r| {
                        filter_accreditation_tier(
                            r,
                            &sinta_ranks,
                            params.include_non_sinta_garuda,
                            &allowed_quartiles,
                            params.filter_quartiles,
                        )
                    },
                )
            };

            // Garuda rows without a journal website are looked up only now, for the records that
            // survived the filters and the cap.
            until_cancelled(
                &cancel_flag,
                garuda::resolve_missing_websites(&client, breaker.clone(), &mut deep_pool, |d, t| {
                    emit_progress(
                        &app,
                        "fase1_portal",
                        d,
                        t,
                        &format!("Alamat situs jurnal {d}/{t}"),
                        "Melengkapi alamat situs jurnal dari Garuda...",
                        started_at,
                        (0, 0, 0, 0),
                    );
                }),
            )
            .await;

            if cancel_flag.load(Ordering::Relaxed) {
                emit_log(&app, "Pencarian dihentikan oleh pengguna.");
                app.send(EngineEvent::SearchComplete {
                    results: vec![],
                    excel_path: String::new(),
                    duration_sec: started_at.elapsed().as_secs_f64(),
                    cancelled: true,
                });
                is_running.store(false, Ordering::SeqCst);
                return;
            }

            // The websites found above can reveal two records of one journal.
            let deep_pool = dedup::deduplicate_and_merge(deep_pool);

            // Smart Cache Hit Partition (< 14 days SQLite WAL): bypass HTTP crawl entirely for cached journals
            let total_deep = deep_pool.len();
            let mut enriched: Vec<JournalRecord> = Vec::with_capacity(total_deep);
            let mut enriched_ranks: Vec<usize> = Vec::with_capacity(total_deep);
            let mut to_crawl: Vec<(usize, JournalRecord)> = Vec::with_capacity(total_deep);
            let mut cache_hits = 0usize;

            {
                let mut cached_batch: Vec<UiJournalItem> = Vec::new();
                let pool = deep_pool.clone();
                let db_hit_map: Vec<Option<JournalRecord>> = with_cache(&cache, move |db| {
                    pool.iter()
                        .map(|r| {
                            if r.website_url.starts_with("http")
                                && !r.website_url.contains("kemdiktisaintek.go.id")
                            {
                                db.get_with_portal_update(&r.website_url, r).ok().flatten()
                            } else {
                                None
                            }
                        })
                        .collect()
                })
                .await
                .unwrap_or_else(|| vec![None; deep_pool.len()]);

                for (rank, (rec, hit_opt)) in
                    deep_pool.into_iter().zip(db_hit_map).enumerate()
                {
                    if let Some(mut cached) = hit_opt {
                        cache_hits += 1;
                        if params.match_enabled {
                            let ms_ref = manuscript_guard.read().await;
                            let (sc, lbl, rsn) =
                                doc_matcher::compute_match_score(&cached, &keywords, ms_ref.as_ref());
                            cached.match_score = sc;
                            cached.match_label = lbl;
                            cached.match_reasons = rsn;
                        }
                        cached.apply_display_currency(params.display_currency, params.usd_to_idr);
                        cached_batch.push(UiJournalItem::from(&cached));
                        enriched.push(cached);
                        enriched_ranks.push(rank);
                    } else {
                        to_crawl.push((rank, rec));
                    }
                }

                if !cached_batch.is_empty() {
                    let kpi = compute_kpi(&enriched);
                    emit_progress(
                        &app,
                        "fase2_deep",
                        enriched.len(),
                        total_deep,
                        "Memuat data terverifikasi dari cache lokal...",
                        &format!(
                            "Smart Cache Hit: {cache_hits}/{total_deep} jurnal dimuat instan..."
                        ),
                        started_at,
                        kpi,
                    );
                    app.send(EngineEvent::ResultBatch(cached_batch));
                }
            }

            if cache_hits > 0 {
                emit_log(
                    &app,
                    format!(
                        "⚡ Smart Cache Hit: {cache_hits} dari {total_deep} jurnal dimuat instan dari SQLite (< 14 hari); deep crawl OJS untuk {} jurnal baru...",
                        to_crawl.len()
                    ),
                );
            } else {
                emit_log(
                    &app,
                    format!(
                        "Fase 2: Deep Crawl OJS ({total_deep} jurnal kandidat setelah deduplikasi & pre-filter SINTA)...",
                    ),
                );
            }

            // PHASE 2: Concurrent OJS Deep Crawl for cache misses (CPU-adaptive semaphore) + Auto-Save
            // Slow-Host Deprioritization: prioritize responsive hosts first so workers don't get stuck
            to_crawl.sort_by_key(|(_, rec)| {
                let target_url = if !rec.website_url.is_empty() {
                    &rec.website_url
                } else if !rec.garuda_url.is_empty() {
                    &rec.garuda_url
                } else {
                    &rec.sinta_url
                };
                crate::scraper::is_slow_host(target_url)
            });

            let sem = Arc::new(Semaphore::new(effective_max_workers()));
            let mut deep_set = JoinSet::new();
            let mut host_slots = HashMap::new();
            for (idx, rec) in to_crawl {
                let c = client.clone();
                let br = breaker.clone();
                let db = cache.clone();
                let store = cache.clone();
                let sem_c = sem.clone();
                let cf = cancel_flag.clone();
                let host_sem = host_slot(&mut host_slots, &rec.website_url);
                let crawl = async move {
                    if !needs_crawl(&rec) {
                        return rec;
                    };
                    // Host first: a journal waiting for its host holds no global slot, and its
                    // deadline has not started yet.
                    let _host_permit = match host_sem {
                        Some(sem) => sem.acquire_owned().await.ok(),
                        None => None,
                    };
                    let Ok(_permit) = sem_c.acquire().await else {
                        return rec;
                    };
                    let crawl =
                        ojs_deep::deep_enrich_record(&c, br, db, rec.clone(), cf.clone());
                    match until_cancelled(&cf, crawl).await {
                        Some(enriched) => enriched,
                        None => mark_not_checked(rec),
                    }
                };
                deep_set.spawn(async move {
                    let rec = crawl.await;
                    // Here, before the match score and the display currency of this search are
                    // applied, and after the crawl gave its slots back.
                    let row = rec.clone();
                    if let Some(Err(e)) =
                        with_cache(&store, move |db| db.put_for_offline(&row)).await
                    {
                        tracing::warn!("offline cache write failed: {e}");
                    }
                    (idx, rec)
                });
            }

            let mut pending_batch: Vec<UiJournalItem> = Vec::new();
            while let Some(joined) = deep_set.join_next().await {
                if let Ok((rank, mut rec)) = joined {
                    // Preliminary match score for live UI streaming
                    if params.match_enabled {
                        let ms_ref = manuscript_guard.read().await;
                        let (sc, lbl, rsn) =
                            doc_matcher::compute_match_score(&rec, &keywords, ms_ref.as_ref());
                        rec.match_score = sc;
                        rec.match_label = lbl;
                        rec.match_reasons = rsn;
                    }
                    let done_now = enriched.len() + 1;
                    rec.apply_display_currency(params.display_currency, params.usd_to_idr);
                    pending_batch.push(UiJournalItem::from(&rec));
                    let title_snap = rec.title.clone();
                    enriched.push(rec);
                    enriched_ranks.push(rank);

                    let kpi = compute_kpi(&enriched);
                    emit_progress(
                        &app,
                        "fase2_deep",
                        done_now,
                        total_deep,
                        &title_snap,
                        &format!("Memeriksa biaya & jadwal ({done_now}/{total_deep} jurnal)..."),
                        started_at,
                        kpi,
                    );

                    if pending_batch.len() >= 10 || done_now == total_deep {
                        app.send(EngineEvent::ResultBatch(std::mem::take(&mut pending_batch)));
                    }

                    // Incremental auto-save every 50 enriched records
                    if done_now.is_multiple_of(AUTOSAVE_INTERVAL_ITEMS)
                        && !enriched.is_empty()
                        && !cancel_flag.load(Ordering::Relaxed)
                    {
                        let snap = enriched.clone();
                        let kw_s = kw_label.clone();
                        let fmts = params.formats.clone();
                        let app_s = app.clone();
                        let ex_s = last_excel_path.clone();
                        tokio::spawn(async move {
                            if let Ok(Ok(bundle)) = tokio::task::spawn_blocking(move || {
                                exporter::write_all_exports_sync(&snap, &kw_s, &fmts, true)
                            })
                            .await
                            {
                                if let Some(p) = bundle.excel_path {
                                    let mut w = ex_s.write().await;
                                    if w.is_none() {
                                        *w = Some(p.clone());
                                    }
                                    app_s.send(EngineEvent::AutosaveDone {
                                        path: p,
                                        count: done_now,
                                    });
                                }
                            }
                        });
                    }
                }
            }
            in_candidate_order(enriched_ranks, enriched)
        };

        if cancel_flag.load(Ordering::Relaxed) {
            let ui_partial: Vec<UiJournalItem> =
                enriched_list.iter().map(UiJournalItem::from).collect();
            {
                let mut cur_w = current_results.write().await;
                *cur_w = enriched_list;
            }
            emit_log(&app, "Pencarian dihentikan; hasil parsial disimpan.");
            app.send(EngineEvent::SearchComplete {
                results: ui_partial,
                excel_path: String::new(),
                duration_sec: started_at.elapsed().as_secs_f64(),
                cancelled: true,
            });
            is_running.store(false, Ordering::SeqCst);
            return;
        }

        // Apply strict filters cleanly after deep crawl (keep small buffer above target before Phase 3 AI)
        let mut survivors = enriched_list;
        apply_strict_filters(&mut survivors, &params);

        // Sort highest relevance + affordability first (or nearest schedule when enabled)
        let cur_month_num = Local::now().month() as u8;
        survivors.sort_by(|a, b| {
            if params.sort_by_nearest_schedule {
                next_issue_distance(&a.publish_month_nums, cur_month_num)
                    .cmp(&next_issue_distance(&b.publish_month_nums, cur_month_num))
                    .then_with(|| b.match_score.total_cmp(&a.match_score))
                    .then_with(|| a.biaya_sort_idr().cmp(&b.biaya_sort_idr()))
            } else {
                b.match_score
                    .total_cmp(&a.match_score)
                    .then_with(|| a.biaya_sort_idr().cmp(&b.biaya_sort_idr()))
            }
        });
        survivors.truncate(target.saturating_add(16));

        // PHASE 3: Multi-Provider Match & Selective AI Enrichment
        let active_matcher = matcher_cfg_guard.read().await.clone();
        if params.use_ai
            && !params.offline_mode
            && !survivors.is_empty()
            && !cancel_flag.load(Ordering::Relaxed)
        {
            let kpi = compute_kpi(&survivors);
            until_cancelled(&cancel_flag, async {
            match active_matcher.normalized_mode() {
                "cloud" => {
                    if active_matcher.cloud_api_key.trim().is_empty() {
                        emit_log(
                            &app,
                            "ℹ️ Mode Cloud AI dipilih namun API Key belum diisi, memakai Built-in Smart Matcher.",
                        );
                    } else {
                        let prov = active_matcher.normalized_provider().to_uppercase();
                        emit_log(
                            &app,
                            format!(
                                "Fase 3: Pengayaan AI Cloud {prov} ({}) untuk maks 8 jurnal prioritas...",
                                active_matcher.effective_cloud_model()
                            ),
                        );
                        cloud::enrich_records_cloud(
                            &ai_client,
                            &mut survivors,
                            params.usd_to_idr,
                            &active_matcher,
                            cancel_flag.clone(),
                            |d, t, title| {
                                emit_progress(
                                    &app,
                                    "fase3_ai",
                                    d,
                                    t,
                                    title,
                                    &format!("Validasi Cloud AI ({d}/{t} jurnal prioritas)..."),
                                    started_at,
                                    kpi,
                                );
                            },
                        )
                        .await;
                    }
                }
                "ollama" => {
                    emit_log(
                        &app,
                        "Fase 3: Validasi cerdas AI Ollama selektif (maks 8 jurnal prioritas, batas 45 dtk)...",
                    );
                    let ollama_m = params
                        .ai_model
                        .as_deref()
                        .or(Some(active_matcher.ollama_model.as_str()));
                    let skipped = ollama::enrich_records_selective(
                        &ai_client,
                        &mut survivors,
                        params.usd_to_idr,
                        ollama_m,
                        cancel_flag.clone(),
                        |d, t, title| {
                            emit_progress(
                                &app,
                                "fase3_ai",
                                d,
                                t,
                                title,
                                &format!("Validasi AI Ollama ({d}/{t} jurnal prioritas)..."),
                                started_at,
                                kpi,
                            );
                        },
                    )
                    .await;
                    if let Some(note) = skipped {
                        app.send(EngineEvent::AiSkipped(note));
                    }
                }
                _ => {
                    emit_log(
                        &app,
                        "Fase 3: Built-in Smart Matcher (Bilingual BM25 + Sinonim ID/EN) aktif tanpa perlu AI eksternal.",
                    );
                }
            }
            })
            .await;
        }

        // Recompute final match score after any AI focus enrichment
        if params.match_enabled {
            let ms_ref = manuscript_guard.read().await;
            for rec in &mut survivors {
                let (sc, lbl, rsn) =
                    doc_matcher::compute_match_score(rec, &keywords, ms_ref.as_ref());
                rec.match_score = sc;
                rec.match_label = lbl;
                rec.match_reasons = rsn;
                if rec.ai_source.is_empty() {
                    rec.ai_source = "Built-in Smart (BM25+ID/EN)".to_string();
                }
            }
            #[cfg(feature = "plus")]
            if !survivors.is_empty() {
                let used_ollama = crate::plus::semantic::rerank_candidates(
                    &ai_client,
                    &mut survivors,
                    &keywords,
                    ms_ref.as_ref(),
                )
                .await;
                if let Some(emb_m) = used_ollama {
                    emit_log(
                        &app,
                        format!(
                            "🧠 Semantic Reranker Plus aktif (Pure Rust 256-D + Ollama {emb_m} GPU + Citation Velocity)."
                        ),
                    );
                } else {
                    emit_log(
                        &app,
                        "🧠 Semantic Reranker Plus aktif (Pure Rust 256-D + Citation Velocity).",
                    );
                }
            }
        }

        // Post-enrichment strict Budget Gate: ensure Phase 3 AI updates obey only_free / min_rp..=max_rp
        let pre_strict_len = survivors.len();
        apply_strict_filters(&mut survivors, &params);
        if survivors.len() < pre_strict_len {
            let dropped = pre_strict_len - survivors.len();
            emit_log(
                &app,
                format!("🛡️ Budget Gate pasca-AI: {dropped} jurnal disaring karena di luar batas biaya/filter."),
            );
        }
        survivors.sort_by(|a, b| {
            if params.sort_by_nearest_schedule {
                next_issue_distance(&a.publish_month_nums, cur_month_num)
                    .cmp(&next_issue_distance(&b.publish_month_nums, cur_month_num))
                    .then_with(|| b.match_score.total_cmp(&a.match_score))
                    .then_with(|| a.biaya_sort_idr().cmp(&b.biaya_sort_idr()))
            } else {
                b.match_score
                    .total_cmp(&a.match_score)
                    .then_with(|| a.biaya_sort_idr().cmp(&b.biaya_sort_idr()))
            }
        });
        survivors.truncate(target);
        for rec in &mut survivors {
            rec.apply_display_currency(params.display_currency, params.usd_to_idr);
        }

        // PHASE 4: Sync-Offloaded Exports (.xlsx, .md, .csv, _LIST.txt)
        let kpi_final = compute_kpi(&survivors);
        emit_progress(
            &app,
            "fase4_export",
            survivors.len(),
            survivors.len(),
            "Menulis laporan Excel, Markdown & Daftar WA...",
            "Menyimpan hasil ke folder output...",
            started_at,
            kpi_final,
        );

        let export_recs = survivors.clone();
        let kw_exp = kw_label.clone();
        let fmts_exp = params.formats.clone();
        let excel_path = match tokio::task::spawn_blocking(move || {
            exporter::write_all_exports_sync(&export_recs, &kw_exp, &fmts_exp, false)
        })
        .await
        {
            Ok(Ok(bundle)) => {
                if let Some(ref p) = bundle.excel_path {
                    emit_log(&app, format!("📊 Excel disimpan: {p}"));
                }
                if let Some(ref p) = bundle.markdown_path {
                    emit_log(&app, format!("📝 Markdown disimpan: {p}"));
                }
                bundle.excel_path.unwrap_or_default()
            }
            _ => String::new(),
        };

        {
            let mut ex_w = last_excel_path.write().await;
            *ex_w = (!excel_path.is_empty()).then_some(excel_path.clone());
        }

        let ui_results: Vec<UiJournalItem> = survivors.iter().map(UiJournalItem::from).collect();
        {
            let mut cur_w = current_results.write().await;
            *cur_w = survivors;
        }

        let duration_sec = started_at.elapsed().as_secs_f64();
        emit_log(
            &app,
            format!("✅ {}", search_summary(&ui_results, duration_sec)),
        );

        app.send(EngineEvent::SearchComplete {
            results: ui_results,
            excel_path,
            duration_sec,
            cancelled: false,
        });
        is_running.store(false, Ordering::SeqCst);
    });

    Ok(StartSearchResp {
        ok: true,
        message: "Pencarian dimulai".to_string(),
    })
}

pub fn stop_search(engine: &EngineState) {
    engine.cancel_flag.store(true, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accredited_journals_are_crawled_even_when_international_sources_list_them() {
        let mut rec = JournalRecord {
            is_international: true,
            ..Default::default()
        };
        assert!(!needs_crawl(&rec));
        rec.sinta_score = "Sinta 3".to_string();
        assert!(needs_crawl(&rec));
        assert!(needs_crawl(&JournalRecord::default()));
    }

    #[test]
    fn keywords_share_the_pool_wider_when_the_sinta_filter_is_narrow() {
        assert_eq!(keyword_pool_target(2000, 1, 0), 2000);
        assert_eq!(keyword_pool_target(2000, 10, 0), 300);
        assert_eq!(keyword_pool_target(2000, 10, 3), 600);
        assert_eq!(keyword_pool_target(2000, 3, 1), 2000);
        assert_eq!(keyword_pool_target(40, 10, 0), 40);
    }

    fn portal_row(title: &str, issn: &str, portal: &str, rank: &str) -> JournalRecord {
        JournalRecord {
            title: title.to_string(),
            issn: issn.to_string(),
            sinta_score: rank.to_string(),
            publisher: format!("Penerbit menurut {portal}"),
            source_portal: portal.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn candidates_do_not_depend_on_which_portal_answers_first() {
        let keywords = ["sistem informasi".to_string()];
        let mut garuda: Vec<_> = (0..30)
            .map(|i| {
                let title = format!("Jurnal Hukum Wilayah {}", (b'A' + i) as char);
                portal_row(&title, &format!("1000-{i:04}"), "Garuda", "Sinta 4")
            })
            .collect();
        garuda.push(portal_row(
            "Jurnal Sistem Informasi",
            "2000-0001",
            "Garuda",
            "Sinta 3",
        ));
        let sinta = vec![
            portal_row("Jurnal Kedokteran", "2000-0002", "SINTA", "S1"),
            portal_row("Jurnal Sistem Informasi", "2000-0001", "SINTA", "S2"),
            portal_row("Sistem Informasi Bisnis", "2000-0003", "SINTA", "S5"),
        ];
        let select = |parts: [&[JournalRecord]; 2]| {
            select_candidates(parts.concat(), &keywords, None, 5, |_| true)
        };
        let garuda_first = select([&garuda, &sinta]);
        let sinta_first = select([&sinta, &garuda]);
        assert_eq!(
            serde_json::to_string(&garuda_first).unwrap(),
            serde_json::to_string(&sinta_first).unwrap()
        );
        assert_eq!(garuda_first.len(), 5);
        // The relevant journals survive the cap although 30 others arrived before them.
        for rec in &garuda_first[..2] {
            assert!(rec.title.contains("Sistem Informasi"), "{}", rec.title);
        }
        // SINTA decides the rank when the portals disagree.
        let merged = garuda_first.iter().find(|r| r.issn == "2000-0001").unwrap();
        assert_eq!(merged.sinta_rank_num(), Some(2));
    }

    #[test]
    fn crawl_finish_order_does_not_change_the_result_order() {
        let rec = |t: &str| portal_row(t, "", "SINTA", "S2");
        let out = in_candidate_order(vec![2, 0, 1], vec![rec("c"), rec("a"), rec("b")]);
        let titles: Vec<_> = out.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, ["a", "b", "c"]);
    }

    #[test]
    fn journals_on_one_host_share_its_crawl_slots() {
        let mut slots = HashMap::new();
        let a = host_slot(&mut slots, "https://campus.example/index.php/a").unwrap();
        let b = host_slot(&mut slots, "http://CAMPUS.example/b").unwrap();
        let other = host_slot(&mut slots, "https://other.example/c").unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        assert!(!Arc::ptr_eq(&a, &other));
        assert_eq!(a.available_permits(), OJS_MAX_PER_HOST);
        assert!(host_slot(&mut slots, "").is_none());
    }

    #[tokio::test]
    async fn stop_drops_work_that_is_still_running() {
        let flag = AtomicBool::new(false);
        assert_eq!(until_cancelled(&flag, async { 7 }).await, Some(7));
        let stop = async {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            flag.store(true, Ordering::Relaxed);
        };
        let waited = tokio::time::Instant::now();
        let (out, ()) = tokio::join!(until_cancelled(&flag, std::future::pending::<()>()), stop);
        assert_eq!(out, None);
        assert!(waited.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn unread_journal_is_not_shown_as_checked() {
        let rec = mark_not_checked(JournalRecord {
            apc_status: APC_UNKNOWN.to_string(),
            ..Default::default()
        });
        assert_eq!(rec.apc_status, NOT_CHECKED_APC_LABEL);
        assert!(rec.is_incomplete);
        let known = mark_not_checked(JournalRecord {
            apc_status: "Gratis (Rp 0)".to_string(),
            ..Default::default()
        });
        assert_eq!(known.apc_status, "Gratis (Rp 0)");
    }

    fn make_rec(
        title: &str,
        apc_status: &str,
        fee_idr: Option<i64>,
        sinta: &str,
        months: Vec<u8>,
    ) -> JournalRecord {
        JournalRecord {
            title: title.to_string(),
            apc_status: apc_status.to_string(),
            publication_fee_idr: fee_idr,
            sinta_score: sinta.to_string(),
            publish_month_nums: months,
            ..Default::default()
        }
    }

    #[test]
    fn test_strict_budget_and_only_free_post_filter() {
        let free_rec = make_rec(
            "Jurnal Gratis",
            "Gratis (Rp 0)",
            Some(0),
            "Sinta 2",
            vec![3, 9],
        );
        let paid_400k = make_rec(
            "Jurbisman",
            "Rp 400.000",
            Some(400_000),
            "Sinta 2",
            vec![6, 12],
        );
        let paid_3m = make_rec(
            "JSINBIS",
            "Rp 3.000.000",
            Some(3_000_000),
            "Sinta 2",
            vec![6, 12],
        );
        let unknown_rec = make_rec(
            "Jurnal NA",
            crate::config::APC_UNKNOWN,
            None,
            "Sinta 2",
            vec![3, 9],
        );

        // 1) only_free == true MUST allow ONLY Gratis (Rp 0), rejecting paid AND unknown even when include_na == true
        let params_only_free: SearchParams = serde_json::from_value(serde_json::json!({
            "only_free": true,
            "include_na": true,
            "min_rp": 0,
            "max_rp": 1000000
        }))
        .unwrap();
        let mut list1 = vec![
            free_rec.clone(),
            paid_400k.clone(),
            paid_3m.clone(),
            unknown_rec.clone(),
        ];
        apply_strict_filters(&mut list1, &params_only_free);
        assert_eq!(list1.len(), 1);
        assert_eq!(list1[0].title, "Jurnal Gratis");

        // 2) Budget range 0..=1_000_000 with include_na == false keeps Gratis + 400k, rejects 3M & NA
        let params_budget: SearchParams = serde_json::from_value(serde_json::json!({
            "only_free": false,
            "include_na": false,
            "min_rp": 0,
            "max_rp": 1000000
        }))
        .unwrap();
        let mut list2 = vec![
            free_rec.clone(),
            paid_400k.clone(),
            paid_3m.clone(),
            unknown_rec.clone(),
        ];
        apply_strict_filters(&mut list2, &params_budget);
        let titles2: Vec<&str> = list2.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles2, vec!["Jurnal Gratis", "Jurbisman"]);

        // 3) Budget min_rp = 200_000..=1_000_000 rejects Gratis (0) and 3M, keeps only 400k
        let params_min_200k: SearchParams = serde_json::from_value(serde_json::json!({
            "only_free": false,
            "include_na": false,
            "min_rp": 200000,
            "max_rp": 1000000
        }))
        .unwrap();
        let mut list3 = vec![free_rec, paid_400k, paid_3m, unknown_rec];
        apply_strict_filters(&mut list3, &params_min_200k);
        assert_eq!(list3.len(), 1);
        assert_eq!(list3[0].title, "Jurbisman");
    }

    #[test]
    fn test_strict_sinta_filter_excludes_unranked_garuda() {
        let mut s2 = make_rec(
            "Jurnal Sinta 2",
            "Gratis (Rp 0)",
            Some(0),
            "Sinta 2",
            vec![3, 9],
        );
        s2.source_portal = "SINTA + Garuda".to_string();

        let mut s5 = make_rec(
            "Jurnal Sinta 5",
            "Gratis (Rp 0)",
            Some(0),
            "Sinta 5",
            vec![3, 9],
        );
        s5.source_portal = "SINTA".to_string();

        let mut garuda_only = make_rec(
            "Jurnal Garuda Non-SINTA",
            "Gratis (Rp 0)",
            Some(0),
            crate::config::INFO_NOT_FOUND,
            vec![3, 9],
        );
        garuda_only.source_portal = "Garuda".to_string();

        let mut dormant_s2 = make_rec(
            "Jurnal Dorman 2020",
            "Gratis (Rp 0)",
            Some(0),
            "Sinta 2",
            vec![3],
        );
        dormant_s2.is_dormant = true;
        dormant_s2.last_issue_year = Some(2020);

        let params_strict: SearchParams = serde_json::from_value(serde_json::json!({
            "sinta": [1, 2, 3],
            "include_non_sinta_garuda": false,
            "exclude_dormant": true
        }))
        .unwrap();

        let mut pool = vec![
            s2.clone(),
            s5.clone(),
            garuda_only.clone(),
            dormant_s2.clone(),
        ];
        apply_strict_filters(&mut pool, &params_strict);
        assert_eq!(pool.len(), 1);
        assert_eq!(pool[0].title, "Jurnal Sinta 2");

        // When include_non_sinta_garuda = true and exclude_dormant = false, both unranked Garuda and dormant S2 are retained
        let params_relaxed: SearchParams = serde_json::from_value(serde_json::json!({
            "sinta": [1, 2, 3],
            "include_non_sinta_garuda": true,
            "exclude_dormant": false
        }))
        .unwrap();
        let mut pool2 = vec![s2, s5, garuda_only, dormant_s2];
        apply_strict_filters(&mut pool2, &params_relaxed);
        let titles: Vec<&str> = pool2.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(
            titles,
            vec![
                "Jurnal Sinta 2",
                "Jurnal Garuda Non-SINTA",
                "Jurnal Dorman 2020"
            ]
        );
    }

    #[test]
    fn chosen_sinta_ranks_are_strict_for_international_journals_too() {
        let journal = |title: &str, rank: &str, international: bool| JournalRecord {
            title: title.to_string(),
            sinta_score: rank.to_string(),
            is_international: international,
            quartile: international.then(|| "Q2".to_string()),
            ..Default::default()
        };
        let pool = vec![
            journal("s2", "Sinta 2", false),
            journal("s3", "Sinta 3", false),
            journal("intl s2", "Sinta 2", true),
            journal("intl s4", "Sinta 4", true),
            journal("intl tanpa sinta", "-", true),
            journal("s6", "Sinta 6", false),
        ];
        let kept = |sinta: &[u8]| {
            let params: SearchParams = serde_json::from_value(serde_json::json!({
                "sinta": sinta,
                "quartiles": ["Q1", "Q2", "Q3", "Q4"],
                "filter_quartiles": true,
                "include_unknown": true
            }))
            .unwrap();
            let mut out = pool.clone();
            apply_strict_filters(&mut out, &params);
            out.into_iter().map(|r| r.title).collect::<Vec<_>>()
        };
        assert_eq!(kept(&[3, 4, 5]), ["s3", "intl s4"]);
        // "Semua": every rank or none selected lets international journals in.
        for all in [&[1, 2, 3, 4, 5, 6][..], &[]] {
            assert!(
                kept(all).contains(&"intl tanpa sinta".to_string()),
                "{all:?}"
            );
        }
    }

    #[test]
    fn test_only_open_submission_strict_filter() {
        let mut open_rec = make_rec(
            "Jurnal Open CFP",
            "Gratis (Rp 0)",
            Some(0),
            "Sinta 3",
            vec![6],
        );
        open_rec.submission_open = Some(true);

        let mut closed_rec = make_rec(
            "Jurnal Closed",
            "Gratis (Rp 0)",
            Some(0),
            "Sinta 3",
            vec![6],
        );
        closed_rec.submission_open = Some(false);

        let mut unknown_rec = make_rec(
            "Jurnal Unknown",
            "Gratis (Rp 0)",
            Some(0),
            "Sinta 3",
            vec![6],
        );
        unknown_rec.submission_open = None;

        let params_only_open: SearchParams = serde_json::from_value(serde_json::json!({
            "sinta": [3],
            "only_open_submission": true
        }))
        .unwrap();
        let mut pool = vec![open_rec.clone(), closed_rec.clone(), unknown_rec.clone()];
        apply_strict_filters(&mut pool, &params_only_open);
        assert_eq!(pool.len(), 1);
        assert_eq!(pool[0].title, "Jurnal Open CFP");

        let params_all: SearchParams = serde_json::from_value(serde_json::json!({
            "sinta": [3],
            "only_open_submission": false
        }))
        .unwrap();
        let mut pool2 = vec![open_rec, closed_rec, unknown_rec];
        apply_strict_filters(&mut pool2, &params_all);
        assert_eq!(pool2.len(), 3);
    }

    #[test]
    fn pool_target_standard_cap() {
        assert_eq!(pool_target_for(1000, false), 1500);
    }

    #[test]
    fn pool_target_plus_cap() {
        assert_eq!(pool_target_for(5000, true), 3000);
    }

    #[test]
    fn pool_target_floor() {
        assert_eq!(pool_target_for(5, false), 40);
    }
}
