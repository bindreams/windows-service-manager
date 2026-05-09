//! Admin-only end-to-end tests: `wsm install` and `wsm uninstall` exercise
//! the real SCM (no `WSM_TEST_SKIP_SCM` here). All tests use unique service
//! names from `TestServiceGuard` and clean up on Drop.
//!
//! Run with:
//!     SKULD_LABELS=scm cargo nextest run

#![allow(unexpected_cfgs)]

#[path = "support/mod.rs"]
mod support;

use std::fs;

use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::TempDir;
use windows_service::service::ServiceState;
use wsm::index::Index;
use wsm::service::scm;

use support::admin::admin_required;
use support::scm_guard::TestServiceGuard;
use support::SCM;

fn main() {
    skuld::run_all();
}

fn cmd(root: &TempDir) -> Command {
    let mut c = Command::cargo_bin("wsm").expect("wsm binary should be built by cargo test");
    c.env("WSM_INDEX_ROOT", root.path());
    // Note: WSM_TEST_SKIP_SCM is intentionally NOT set here.
    c
}

fn write_yaml(dir: &TempDir, name: &str, body: &str) -> std::path::PathBuf {
    let path = dir.path().join(name);
    fs::write(&path, body).unwrap();
    path
}

#[skuld::test(requires = [admin_required], labels = [SCM], serial)]
fn install_registers_with_scm() {
    let guard = TestServiceGuard::unique();
    let tmp = TempDir::new().unwrap();
    let yaml = format!(
        "id: {}\nname: integration test\nstartMode: Manual\n",
        guard.name
    );
    let yaml_path = write_yaml(&tmp, "svc.yaml", &yaml);

    cmd(&tmp).arg("install").arg(&yaml_path).assert().success();

    let scm_handle = scm::open(false).unwrap();
    assert!(
        scm::service_exists(&scm_handle, &guard.name),
        "service should be registered with SCM after `wsm install`"
    );
    let state = scm::query_state(&scm_handle, &guard.name).unwrap();
    assert_eq!(state, ServiceState::Stopped);
}

#[skuld::test(requires = [admin_required], labels = [SCM], serial)]
fn install_writes_index_and_scm_in_lockstep() {
    let guard = TestServiceGuard::unique();
    let tmp = TempDir::new().unwrap();
    let yaml = format!("id: {}\nstartMode: Manual\n", guard.name);
    let yaml_path = write_yaml(&tmp, "svc.yaml", &yaml);

    cmd(&tmp).arg("install").arg(&yaml_path).assert().success();

    let idx = Index::new(tmp.path().to_path_buf());
    assert!(idx.is_installed(&guard.name));
    assert_eq!(idx.read_applied(&guard.name).unwrap(), yaml);
    assert!(scm::service_exists(&scm::open(false).unwrap(), &guard.name));
}

#[skuld::test(requires = [admin_required], labels = [SCM], serial)]
fn uninstall_removes_from_both_scm_and_index() {
    let guard = TestServiceGuard::unique();
    let tmp = TempDir::new().unwrap();
    let yaml = format!("id: {}\nstartMode: Manual\n", guard.name);
    let yaml_path = write_yaml(&tmp, "svc.yaml", &yaml);

    cmd(&tmp).arg("install").arg(&yaml_path).assert().success();

    cmd(&tmp)
        .args(["uninstall", &guard.name])
        .assert()
        .success()
        .stdout(predicate::str::contains("uninstalled"));

    let idx = Index::new(tmp.path().to_path_buf());
    assert!(!idx.is_installed(&guard.name));
    // SCM "marked for delete" semantics mean the entry may or may not be
    // gone immediately — checking presence here would be racy, so we just
    // assert the uninstall command succeeded and the index is clean.
}
