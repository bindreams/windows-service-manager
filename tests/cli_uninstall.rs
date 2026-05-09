//! End-to-end tests for `wsm uninstall` (file-only; SCM integration deferred).

use std::fs;

use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::TempDir;

use wsm::index::Index;

fn main() {
    skuld::run_all();
}

fn cmd(root: &TempDir) -> Command {
    let mut c = Command::cargo_bin("wsm").expect("wsm binary should be built by cargo test");
    c.env("WSM_INDEX_ROOT", root.path());
    // These tests verify the file-side wiring of `wsm uninstall`. SCM
    // deletion is exercised by the admin-required `scm_*` test suites.
    c.env("WSM_TEST_SKIP_SCM", "1");
    c
}

fn install_via_index(idx: &Index, id: &str) {
    idx.install_files(id, &format!("id: {id}\n"), None).unwrap();
}

#[skuld::test]
fn uninstall_removes_installed_service() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    install_via_index(&idx, "echo");

    cmd(&tmp)
        .args(["uninstall", "echo"])
        .assert()
        .success()
        .stdout(predicate::str::contains("uninstalled echo"));

    assert!(!idx.is_installed("echo"));
}

#[skuld::test]
fn uninstall_idempotent_for_unknown_id() {
    let tmp = TempDir::new().unwrap();
    cmd(&tmp)
        .args(["uninstall", "ghost"])
        .assert()
        .success()
        .stdout(predicate::str::contains("not installed"));
}

#[skuld::test]
fn uninstall_resolves_id_from_yaml_path() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    install_via_index(&idx, "by-path");

    let yaml_path = tmp.path().join("svc.yaml");
    fs::write(&yaml_path, "id: by-path\n").unwrap();

    cmd(&tmp)
        .arg("uninstall")
        .arg(&yaml_path)
        .assert()
        .success()
        .stdout(predicate::str::contains("uninstalled by-path"));

    assert!(!idx.is_installed("by-path"));
}

#[skuld::test]
fn uninstall_prefix_removes_matching_services() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    install_via_index(&idx, "wsm-test-a");
    install_via_index(&idx, "wsm-test-b");
    install_via_index(&idx, "production-svc");

    cmd(&tmp)
        .args(["uninstall", "--prefix", "wsm-test-"])
        .assert()
        .success()
        .stdout(predicate::str::contains("uninstalled wsm-test-a"))
        .stdout(predicate::str::contains("uninstalled wsm-test-b"));

    assert!(!idx.is_installed("wsm-test-a"));
    assert!(!idx.is_installed("wsm-test-b"));
    assert!(idx.is_installed("production-svc"));
}

#[skuld::test]
fn uninstall_prefix_with_no_matches_is_quiet_success() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    install_via_index(&idx, "production-svc");

    cmd(&tmp)
        .args(["uninstall", "--prefix", "wsm-test-"])
        .assert()
        .success()
        .stdout(predicate::str::contains("no services matching"));

    assert!(idx.is_installed("production-svc"));
}

#[skuld::test]
fn uninstall_prefix_rejects_empty_string() {
    let tmp = TempDir::new().unwrap();
    cmd(&tmp)
        .args(["uninstall", "--prefix", ""])
        .assert()
        .failure()
        .stderr(predicate::str::contains("must not be empty"));
}
