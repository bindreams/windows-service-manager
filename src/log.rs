//! Wrapper-side tracing setup.
//!
//! v1 routes the wrapper's own observability events through the `tracing`
//! ecosystem to a file at `<root>/services/<id>/wsm.log` (append mode).
//! `wsm logs <id> --wrapper` reads that file.
//!
//! Event Log integration (mc.exe message resource pipeline + ReportEventW)
//! is the v1 plan but lands in a separate commit; this module is the
//! foundation it will plug into.

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::prelude::*;

/// Initialize the tracing subscriber for the wrapper. Returns a
/// `WorkerGuard` whose `Drop` flushes pending log writes — the caller MUST
/// keep it alive for the entire wrapper run.
///
/// The level filter follows `WSM_LOG` (env-filter syntax, e.g. `wsm=debug`)
/// and defaults to `wsm=info`.
pub fn init_wrapper_log(log_path: &Path) -> std::io::Result<WorkerGuard> {
    if let Some(parent) = log_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)?;

    let (writer, guard) = tracing_appender::non_blocking(file);

    let filter = EnvFilter::try_from_env("WSM_LOG").unwrap_or_else(|_| EnvFilter::new("wsm=info"));

    let layer = tracing_subscriber::fmt::layer()
        .with_writer(writer)
        .with_ansi(false)
        .with_target(true)
        .with_thread_ids(false);

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(layer)
        .try_init();

    Ok(guard)
}
