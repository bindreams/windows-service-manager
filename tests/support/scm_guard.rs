//! RAII guard for SCM-installed test services. On `Drop` the service is
//! best-effort stopped and deleted, so a panicking test never leaves a
//! straggler in `services.msc`.
//!
//! Service IDs are constructed as `wsm-test-<pid>-<counter>` so they are
//! unique across:
//! - tests in the same binary (counter)
//! - tests in parallel binaries / nextest workers (PID)
//! - stragglers from prior crashed runs (PID rotates)
//!
//! For belt-and-suspenders cleanup of accumulated stragglers, see
//! `wsm uninstall --prefix wsm-test-`.

use std::sync::atomic::{AtomicU64, Ordering};

use wsm::service::scm;

pub struct TestServiceGuard {
    pub name: String,
}

impl TestServiceGuard {
    pub fn unique() -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        Self {
            name: format!("wsm-test-{pid}-{n}"),
        }
    }
}

impl Drop for TestServiceGuard {
    fn drop(&mut self) {
        let Ok(scm) = scm::open(true) else {
            return;
        };
        // Best-effort: the service may already be gone, may never have been
        // created, or may be in MARKED_FOR_DELETE state. Ignore errors.
        let _ = scm::stop_service(&scm, &self.name);
        let _ = scm::delete_service(&scm, &self.name);
    }
}
