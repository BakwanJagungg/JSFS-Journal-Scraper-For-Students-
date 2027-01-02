use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use thiserror::Error;

thread_local! {
    static PANIC_IS_HANDLED: Cell<bool> = const { Cell::new(false) };
}

/// Run `f`, turning a panic into `None`. The panic is still logged, but the crash dialog stays
/// closed because the caller recovers from it.
pub fn catch_handled<T>(f: impl FnOnce() -> T) -> Option<T> {
    let outer = PANIC_IS_HANDLED.replace(true);
    let out = catch_unwind(AssertUnwindSafe(f)).ok();
    PANIC_IS_HANDLED.set(outer);
    out
}

/// Whether the current thread is inside `catch_handled`; read by the panic hook.
pub fn panic_is_handled() -> bool {
    PANIC_IS_HANDLED.get()
}

/// Unified application error type formatted cleanly for the native desktop UI.
#[derive(Debug, Error)]
pub enum JsfsError {
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Excel export error: {0}")]
    Excel(#[from] rust_xlsxwriter::XlsxError),
    #[error("Document error: {0}")]
    Document(String),
    /// Refused because reading it could exhaust memory; it must not reach another parser either.
    #[error("{0}")]
    UnsafeDocument(String),
    #[error("Invalid parameter: {0}")]
    InvalidInput(String),
    #[error("Operation cancelled")]
    Cancelled,
}

impl serde::Serialize for JsfsError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::ser::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}
