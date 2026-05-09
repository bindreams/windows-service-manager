//! Tests for `wsm logs`. Operates on log files written by some external
//! party (the wrapped child once that part of the wrapper lands; for now,
//! the tests write the log file directly).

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
fn logs_errors_when_service_not_installed() {
    let tmp = TempDir::new().unwrap();
    cmd(&tmp)
        .args(["logs", "ghost"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("not installed"));
}

#[skuld::test]
fn logs_errors_when_log_file_missing() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    idx.install_files("svc", "id: svc\n", None).unwrap();

    cmd(&tmp)
        .args(["logs", "svc"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("does not exist yet"));
}

#[skuld::test]
fn logs_prints_full_file_by_default() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    idx.install_files("svc", "id: svc\n", None).unwrap();

    // Default log location is the per-service dir when log.logpath is unset.
    let log_path = idx.service_dir("svc").join("svc.out.log");
    fs::write(&log_path, "line one\nline two\nline three\n").unwrap();

    cmd(&tmp)
        .args(["logs", "svc"])
        .assert()
        .success()
        .stdout("line one\nline two\nline three\n");
}

#[skuld::test]
fn logs_n_returns_last_n_lines() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    idx.install_files("svc", "id: svc\n", None).unwrap();

    let log_path = idx.service_dir("svc").join("svc.out.log");
    fs::write(&log_path, "a\nb\nc\nd\ne\n").unwrap();

    cmd(&tmp)
        .args(["logs", "-n", "2", "svc"])
        .assert()
        .success()
        .stdout("d\ne\n");
}

#[skuld::test]
fn logs_wrapper_reads_per_service_wsm_log() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    idx.install_files("svc", "id: svc\n", None).unwrap();

    let wsm_log = idx.service_dir("svc").join("wsm.log");
    fs::write(&wsm_log, "wrapper-internal\n").unwrap();

    cmd(&tmp)
        .args(["logs", "--wrapper", "svc"])
        .assert()
        .success()
        .stdout(predicate::str::contains("wrapper-internal"));
}

#[skuld::test]
fn logs_uses_log_logpath_from_yaml() {
    let tmp = TempDir::new().unwrap();
    let log_dir = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());

    let yaml = format!(
        "id: svc\nlog:\n  mode: append\n  logpath: {}\n",
        log_dir.path().display().to_string().replace('\\', "\\\\")
    );
    idx.install_files("svc", &yaml, None).unwrap();

    let log_path = log_dir.path().join("svc.out.log");
    fs::write(&log_path, "from-custom-path\n").unwrap();

    cmd(&tmp)
        .args(["logs", "svc"])
        .assert()
        .success()
        .stdout("from-custom-path\n");
}
