//! End-to-end tests for `wsm diff` — the pending-edits half (config.yaml
//! vs applied.yaml). Out-of-band SCM drift detection is exercised in
//! `tests/scm_diff.rs` (admin only).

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
    c.env("WSM_TEST_SKIP_SCM", "1");
    c
}

#[skuld::test]
fn diff_clean_when_config_matches_applied() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    idx.install_files("svc", "id: svc\n", None).unwrap();

    cmd(&tmp)
        .args(["diff", "svc"])
        .assert()
        .success()
        .stdout(predicate::str::contains("no pending edits"));
}

#[skuld::test]
fn diff_shows_unified_diff_for_pending_edits() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    idx.install_files("svc", "id: svc\n", None).unwrap();
    fs::write(idx.config_path("svc"), "id: svc\nname: New\n").unwrap();

    cmd(&tmp)
        .args(["diff", "svc"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Pending edits"))
        .stdout(predicate::str::contains("--- applied.yaml"))
        .stdout(predicate::str::contains("+++ config.yaml"))
        .stdout(predicate::str::contains("+name: New"));
}

#[skuld::test]
fn diff_errors_for_unknown_service() {
    let tmp = TempDir::new().unwrap();
    cmd(&tmp)
        .args(["diff", "ghost"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("not installed"));
}

#[skuld::test]
fn diff_json_envelope() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    idx.install_files("svc", "id: svc\n", None).unwrap();
    fs::write(idx.config_path("svc"), "id: svc\nname: New\n").unwrap();

    let out = cmd(&tmp)
        .args(["--json", "diff", "svc"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let v: serde_json::Value = serde_json::from_slice(&out).expect("valid JSON");
    assert_eq!(v["wsm_version"], 1);
    assert_eq!(v["command"], "diff");
    assert_eq!(v["data"]["id"], "svc");
    assert!(
        v["data"]["pending"]
            .as_str()
            .unwrap()
            .contains("+name: New")
    );
    assert!(v["data"]["drift"].as_array().unwrap().is_empty());
}
