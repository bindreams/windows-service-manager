//! End-to-end tests for `wsm apply` (file-only mode via WSM_TEST_SKIP_SCM).
//! The full SCM-side apply is verified in `tests/scm_apply.rs` (admin only).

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

fn install_initial(idx: &Index, id: &str, body: &str) {
    idx.install_files(id, body, None).unwrap();
}

#[skuld::test]
fn apply_no_changes_reports_noop() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    install_initial(&idx, "svc", "id: svc\n");

    cmd(&tmp)
        .args(["apply", "svc"])
        .assert()
        .success()
        .stdout(predicate::str::contains("no changes"));
}

#[skuld::test]
fn apply_updates_applied_yaml() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    install_initial(&idx, "svc", "id: svc\n");

    // Edit config.yaml in place (as a user would).
    fs::write(idx.config_path("svc"), "id: svc\nname: New Name\n").unwrap();

    cmd(&tmp)
        .args(["apply", "svc"])
        .assert()
        .success()
        .stdout(predicate::str::contains("applied svc"));

    assert_eq!(
        idx.read_applied("svc").unwrap(),
        "id: svc\nname: New Name\n"
    );
    assert!(
        idx.detect_pending("svc").unwrap().is_none(),
        "pending.yaml should be cleared after a successful apply"
    );
}

#[skuld::test]
fn apply_errors_for_unknown_service() {
    let tmp = TempDir::new().unwrap();
    cmd(&tmp)
        .args(["apply", "nope"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("not installed"));
}

#[skuld::test]
fn apply_resolves_subject_from_yaml_path() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    install_initial(&idx, "by-path", "id: by-path\n");
    fs::write(
        idx.config_path("by-path"),
        "id: by-path\ndescription: from-path\n",
    )
    .unwrap();

    let yaml_path = tmp.path().join("svc.yaml");
    fs::write(&yaml_path, "id: by-path\n").unwrap();

    cmd(&tmp)
        .arg("apply")
        .arg(&yaml_path)
        .assert()
        .success()
        .stdout(predicate::str::contains("applied by-path"));

    assert_eq!(
        idx.read_applied("by-path").unwrap(),
        "id: by-path\ndescription: from-path\n"
    );
}

#[skuld::test]
fn apply_recovers_from_stray_pending() {
    // Simulate a previous apply that crashed between write_pending and
    // commit_pending: pending.yaml exists, applied.yaml is the older state.
    // Re-running apply with config.yaml matching pending.yaml must complete
    // the commit so applied.yaml ends up correct.
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    install_initial(&idx, "svc", "id: svc\n");

    // Hand-craft the mid-apply state.
    fs::write(idx.config_path("svc"), "id: svc\nname: Updated\n").unwrap();
    idx.write_pending("svc", "id: svc\nname: Updated\n")
        .unwrap();

    cmd(&tmp).args(["apply", "svc"]).assert().success();

    assert_eq!(idx.read_applied("svc").unwrap(), "id: svc\nname: Updated\n");
    assert!(idx.detect_pending("svc").unwrap().is_none());
}
