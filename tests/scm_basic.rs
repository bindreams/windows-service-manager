//! Smoke tests for `wsm::service::scm`: minimal create / query / delete
//! cycles against the real SCM.
//!
//! All tests are admin-only and labeled `SCM`. Run with:
//!     SKULD_LABELS=scm cargo nextest run

#![allow(unexpected_cfgs)]

#[path = "support/mod.rs"]
mod support;

use std::path::PathBuf;

use windows_service::service::{ServiceStartType, ServiceState};
use wsm::service::scm::{self, CreateParams};

use support::admin::admin_required;
use support::scm_guard::TestServiceGuard;
use support::SCM;

fn main() {
    skuld::run_all();
}

/// A binary that exists on every Windows install and is never the right
/// thing to register as a service. We use it as a placeholder path because
/// these tests never actually start the service — only create/query/delete.
fn placeholder_binary() -> PathBuf {
    PathBuf::from(r"C:\Windows\System32\cmd.exe")
}

#[skuld::test(requires = [admin_required], labels = [SCM], serial)]
fn open_scm_read_only_succeeds() {
    let _ = scm::open(false).expect("CONNECT-only SCM open should succeed");
}

#[skuld::test(requires = [admin_required], labels = [SCM], serial)]
fn open_scm_for_create_succeeds_with_admin() {
    let _ = scm::open(true).expect("CREATE_SERVICE SCM open should succeed when elevated");
}

#[skuld::test(requires = [admin_required], labels = [SCM], serial)]
fn create_then_delete_service() {
    let guard = TestServiceGuard::unique();
    let scm = scm::open(true).expect("open SCM");

    let params = CreateParams {
        id: &guard.name,
        display_name: "wsm test create-then-delete",
        description: None,
        start_type: ServiceStartType::OnDemand,
        delayed_auto_start: false,
        depend: vec![],
        account_name: None,
        account_password: None,
        binary_path: placeholder_binary(),
        launch_args: vec!["/c", "exit", "0"],
    };
    scm::create_service(&scm, &params).expect("CreateService");
    assert!(scm::service_exists(&scm, &guard.name));

    scm::delete_service(&scm, &guard.name).expect("DeleteService");
    // After DeleteService the SCM entry is "marked for delete"; it remains
    // until all handles close. We don't assert non-existence immediately.
}

#[skuld::test(requires = [admin_required], labels = [SCM], serial)]
fn created_service_has_stopped_state() {
    let guard = TestServiceGuard::unique();
    let scm = scm::open(true).expect("open SCM");

    let params = CreateParams {
        id: &guard.name,
        display_name: "wsm test query-state",
        description: Some("integration test for wsm::service::scm"),
        start_type: ServiceStartType::OnDemand,
        delayed_auto_start: false,
        depend: vec![],
        account_name: None,
        account_password: None,
        binary_path: placeholder_binary(),
        launch_args: vec!["/c", "exit", "0"],
    };
    scm::create_service(&scm, &params).expect("CreateService");

    let state = scm::query_state(&scm, &guard.name).expect("QueryServiceStatus");
    assert_eq!(state, ServiceState::Stopped);
    // guard's Drop deletes the service.
}

#[skuld::test(requires = [admin_required], labels = [SCM], serial)]
fn create_with_dependencies_does_not_error() {
    let guard = TestServiceGuard::unique();
    let scm = scm::open(true).expect("open SCM");

    // RpcSs is a service that exists on every modern Windows — used here
    // only to confirm the dependency-encoding path works end-to-end.
    let params = CreateParams {
        id: &guard.name,
        display_name: "wsm test dependencies",
        description: None,
        start_type: ServiceStartType::OnDemand,
        delayed_auto_start: false,
        depend: vec!["RpcSs"],
        account_name: None,
        account_password: None,
        binary_path: placeholder_binary(),
        launch_args: vec!["/c", "exit", "0"],
    };
    scm::create_service(&scm, &params).expect("CreateService with dependencies");
}
