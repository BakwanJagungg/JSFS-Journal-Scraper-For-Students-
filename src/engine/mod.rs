pub mod ai_ops;
pub mod cache_ops;
pub mod file_ops;
pub mod manuscript;
pub mod search;
pub mod updater;

use crate::config::MatcherConfig;
use crate::models::{JournalRecord, ManuscriptMeta, ProgressEvent, UiJournalItem};
use crate::{cache, config, scraper};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, RwLock};

use self::ai_ops::{AiActionResp, AiStatusExtended};
use self::manuscript::ManuscriptSummary;

#[derive(Debug, Clone)]
pub enum ManualUpdateResult {
    Checking,
    UpToDate {
        latest_tag: String,
        html_url: String,
    },
    UpdateAvailable {
        latest_tag: String,
        body: String,
        html_url: String,
    },
    Error(String),
}

/// Events emitted asynchronously from background Tokio workers to the native GUI thread.
#[derive(Debug, Clone)]
pub enum EngineEvent {
    LogLine(String),
    Progress(ProgressEvent),
    ResultBatch(Vec<UiJournalItem>),
    AutosaveDone {
        path: String,
        count: usize,
    },
    TargetedExportDone {
        ext: String,
        path: String,
        count: usize,
        scope_label: String,
    },
    SearchComplete {
        results: Vec<UiJournalItem>,
        excel_path: String,
        duration_sec: f64,
        cancelled: bool,
    },
    AiStatusUpdated(AiStatusExtended),
    AiActionDone(AiActionResp),
    AiPullProgress {
        running: bool,
        model_installed: bool,
        task_running: bool,
        task_percent: f64,
        task_message: String,
    },
    ManuscriptLoaded(Result<ManuscriptSummary, String>),
    CacheCleared(Result<(usize, usize), String>),
    SingleUrlAnalyzed(Box<Result<UiJournalItem, String>>),
    FxRateUpdated(Result<i64, String>),
    Toast(String),
    /// AI validation was skipped during a search; shown with the search summary.
    AiSkipped(String),
    /// A newer version is available on GitHub: (tag_name, release_body_snippet)
    UpdateAvailable(String, String),
    /// Progress message during in-app self-update.
    UpdateProgress(String),
    /// Error message if in-app self-update failed.
    UpdateFailed(String),
    /// On-demand check result from Panduan & Tentang.
    ManualUpdateStatus(ManualUpdateResult),
}

/// Thread-safe event broadcaster that wakes the `egui` render loop immediately upon delivery.
#[derive(Clone)]
pub struct EventSink {
    tx: mpsc::UnboundedSender<EngineEvent>,
    ctx: Arc<Mutex<Option<egui::Context>>>,
}

impl EventSink {
    pub fn new(tx: mpsc::UnboundedSender<EngineEvent>) -> Self {
        Self {
            tx,
            ctx: Arc::new(Mutex::new(None)),
        }
    }

    pub fn bind_egui_ctx(&self, ctx: egui::Context) {
        if let Ok(mut guard) = self.ctx.lock() {
            *guard = Some(ctx);
        }
    }

    pub fn send(&self, event: EngineEvent) {
        let _ = self.tx.send(event);
        if let Ok(guard) = self.ctx.lock() {
            if let Some(ref ctx) = *guard {
                ctx.request_repaint();
            }
        }
    }
}

/// Shared backend state decoupled completely from any UI framework.
pub struct EngineState {
    pub cancel_flag: Arc<AtomicBool>,
    pub is_running: Arc<AtomicBool>,
    pub current_results: Arc<RwLock<Vec<JournalRecord>>>,
    pub manuscript: Arc<RwLock<Option<ManuscriptMeta>>>,
    pub last_excel_path: Arc<RwLock<Option<String>>>,
    pub cache: cache::SharedCache,
    /// Crawler client; refuses local and private addresses.
    pub http_client: reqwest::Client,
    /// Client for Ollama and the cloud AI services from the settings.
    pub ai_client: reqwest::Client,
    /// Lives as long as the app, so a refusing host stays left alone across searches.
    pub breaker: Arc<scraper::DomainBreaker>,
    pub matcher_config: Arc<RwLock<MatcherConfig>>,
    pub runtime: tokio::runtime::Runtime,
}

impl EngineState {
    pub fn new() -> Self {
        let http_client = scraper::build_http_client();
        let db = cache::JournalCache::open_default().ok();
        let matcher_cfg = config::load_matcher_config();
        let tokio_workers = if cfg!(feature = "plus") {
            config::logical_cpus().clamp(4, 16)
        } else {
            config::logical_cpus().clamp(2, 4)
        };
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(tokio_workers)
            .enable_all()
            .build()
            .expect("Failed to initialize Tokio multi-thread runtime");
        Self {
            cancel_flag: Arc::new(AtomicBool::new(false)),
            is_running: Arc::new(AtomicBool::new(false)),
            current_results: Arc::new(RwLock::new(Vec::new())),
            manuscript: Arc::new(RwLock::new(None)),
            last_excel_path: Arc::new(RwLock::new(None)),
            cache: Arc::new(Mutex::new(db)),
            http_client,
            ai_client: scraper::build_ai_client(),
            breaker: Arc::new(scraper::DomainBreaker::new()),
            matcher_config: Arc::new(RwLock::new(matcher_cfg)),
            runtime,
        }
    }

    pub fn checkpoint_cache(&self) {
        if let Ok(guard) = self.cache.lock() {
            if let Some(ref db) = *guard {
                db.checkpoint_wal();
            }
        }
    }

    pub fn is_busy(&self) -> bool {
        self.is_running.load(Ordering::SeqCst)
    }
}

impl Default for EngineState {
    fn default() -> Self {
        Self::new()
    }
}
