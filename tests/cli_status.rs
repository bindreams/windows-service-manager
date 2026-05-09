//! Non-admin tests for `wsm status` against a tempdir index.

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
fn status_reports_absent_index_and_skipped_scm() {
    let tmp = TempDir::new().unwrap();
    cmd(&tmp)
        .args(["status", "ghost"])
        .assert()
        .success()
        .stdout(predicate::str::contains("index: absent"))
        .stdout(predicate::str::contains("scm:"));
}

#[skuld::test]
fn status_reports_installed_index() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    idx.install_files("svc", "id: svc\n", None).unwrap();

    cmd(&tmp)
        .args(["status", "svc"])
        .assert()
        .success()
        .stdout(predicate::str::contains("id: svc"))
        .stdout(predicate::str::contains("index: installed"));
}

#[skuld::test]
fn status_resolves_subject_from_yaml_path() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    idx.install_files("by-path", "id: by-path\n", None).unwrap();

    let yaml_path = tmp.path().join("svc.yaml");
    fs::write(&yaml_path, "id: by-path\n").unwrap();

    cmd(&tmp)
        .arg("status")
        .arg(&yaml_path)
        .assert()
        .success()
        .stdout(predicate::str::contains("id: by-path"));
}

#[skuld::test]
fn status_json_envelope() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    idx.install_files("svc", "id: svc\n", None).unwrap();

    let out = cmd(&tmp)
        .args(["--json", "status", "svc"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let v: serde_json::Value = serde_json::from_slice(&out).expect("valid JSON");
    assert_eq!(v["wsm_version"], 1);
    assert_eq!(v["command"], "status");
    assert_eq!(v["data"]["id"], "svc");
    assert_eq!(v["data"]["installed_in_index"], true);
}
