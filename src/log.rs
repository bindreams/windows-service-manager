//! Wrapper-side tracing setup. v1 fans out tracing events to two sinks:
//!
//! 1. A file at `<root>/services/<id>/wsm.log` (append mode), debug-level
//!    by default. `wsm logs <id> --wrapper` reads this.
//! 2. The Windows Event Log, info-level and above, via the `wsm` event
//!    source registered at install time. See [`event_log`] for details on
//!    the message catalogue (`messages/messages.mc`) compiled into wsm.exe
//!    by the build script.

pub mod event_log;

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::prelude::*;

/// Initialize the tracing subscriber for the wrapper. Returns a
/// `WorkerGuard` whose `Drop` flushes pending log writes — the caller MUST
/// keep it alive for the entire wrapper run.
///
/// The level filter follows `WSM_LOG` (env-filter syntax, e.g. `wsm=debug`)
/// and defaults to `wsm=info`. The Event Log layer is best-effort: if
/// `RegisterEventSourceW` fails (e.g., the source has not been registered
/// yet, or this process can't reach the Event Log), only the file sink
/// receives events.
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

    let file_layer = tracing_subscriber::fmt::layer()
        .with_writer(writer)
        .with_ansi(false)
        .with_target(true)
        .with_thread_ids(false);

    let event_log_layer = event_log::EventLogLayer::new("wsm");

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(event_log_layer)
        .try_init();

    Ok(guard)
}
