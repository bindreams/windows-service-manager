//! Windows Service Control Manager (SCM) operations and the wsm-as-service
//! wrapper runtime.
//!
//! - [`scm`]: thin wrappers over the `windows-service` crate covering the
//!   subset of SCM operations wsm needs (Create / Delete / Change / Query /
//!   Start / Stop). All functions return `Result<_, anyhow::Error>` and
//!   require the calling process to be running with admin privileges for
//!   any mutation; queries work for ordinary users.
//!
//! Future modules (not yet implemented):
//! - `wrapper`: the `wsm run <id>` body — Job Object child, retry loop,
//!   `SetServiceStatus` reporting.
//! - `stop_signal`: CTRL_BREAK + targeted WM_CLOSE protocol.
//! - `failure`: on-failure chain logic and `state.json` persistence.

pub mod failure;
pub mod job_object;
pub mod scm;
pub mod stop_signal;
pub mod wrapper;
