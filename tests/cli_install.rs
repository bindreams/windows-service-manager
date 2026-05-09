//! End-to-end tests for `wsm install` (file-only; SCM integration deferred).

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
    // These tests verify the file-side wiring of `wsm install`. SCM
    // registration is exercised by the admin-required `scm_*` test suites.
    c.env("WSM_TEST_SKIP_SCM", "1");
    c
}

fn write_yaml(dir: &TempDir, name: &str, body: &str) -> std::path::PathBuf {
    let path = dir.path().join(name);
    fs::write(&path, body).unwrap();
    path
}

#[skuld::test]
fn install_creates_index_entry() {
    let tmp = TempDir::new().unwrap();
    let yaml_path = write_yaml(&tmp, "echo.yaml", "id: echo\n");

    cmd(&tmp)
        .arg("install")
        .arg(&yaml_path)
        .assert()
        .success()
        .stdout(predicate::str::contains("installed echo"));

    let idx = Index::new(tmp.path().to_path_buf());
    assert!(idx.is_installed("echo"));
    assert_eq!(idx.read_config("echo").unwrap(), "id: echo\n");
    assert_eq!(idx.read_applied("echo").unwrap(), "id: echo\n");
}

#[skuld::test]
fn install_quiet_suppresses_success_line() {
    let tmp = TempDir::new().unwrap();
    let yaml_path = write_yaml(&tmp, "svc.yaml", "id: svc\n");

    cmd(&tmp)
        .args(["--quiet", "install"])
        .arg(&yaml_path)
        .assert()
        .success()
        .stdout(predicate::str::is_empty());
}

#[skuld::test]
fn install_rejects_invalid_yaml() {
    let tmp = TempDir::new().unwrap();
    let yaml_path = write_yaml(&tmp, "bad.yaml", "id: \"has spaces\"\n");

    cmd(&tmp)
        .arg("install")
        .arg(&yaml_path)
        .assert()
        .failure()
        .stderr(predicate::str::contains("does not match"));
}

#[skuld::test]
fn install_emits_warnings_for_unimplemented_fields() {
    let tmp = TempDir::new().unwrap();
    let yaml_path = write_yaml(
        &tmp,
        "warn.yaml",
        "id: warn\nexecutable: a.exe\npriority: Normal\n",
    );

    cmd(&tmp)
        .arg("install")
        .arg(&yaml_path)
        .assert()
        .success()
        .stderr(predicate::str::contains("/priority"))
        .stderr(predicate::str::contains("not implemented"));
}

#[skuld::test]
fn install_rejects_existing_id_without_force() {
    let tmp = TempDir::new().unwrap();
    let yaml_path = write_yaml(&tmp, "svc.yaml", "id: svc\n");

    cmd(&tmp).arg("install").arg(&yaml_path).assert().success();

    cmd(&tmp)
        .arg("install")
        .arg(&yaml_path)
        .assert()
        .failure()
        .stderr(predicate::str::contains("already installed"));
}

#[skuld::test]
fn install_force_replaces_existing() {
    let tmp = TempDir::new().unwrap();
    let yaml_path = write_yaml(&tmp, "svc.yaml", "id: svc\n");
    cmd(&tmp).arg("install").arg(&yaml_path).assert().success();

    let yaml_path2 = write_yaml(&tmp, "svc2.yaml", "id: svc\nname: New\n");
    cmd(&tmp)
        .args(["install", "--force"])
        .arg(&yaml_path2)
        .assert()
        .success();

    let idx = Index::new(tmp.path().to_path_buf());
    assert_eq!(idx.read_applied("svc").unwrap(), "id: svc\nname: New\n");
}

#[skuld::test]
fn install_rejects_case_insensitive_collision() {
    let tmp = TempDir::new().unwrap();
    let foo_path = write_yaml(&tmp, "Foo.yaml", "id: Foo\n");
    cmd(&tmp).arg("install").arg(&foo_path).assert().success();

    let foo_lower_path = write_yaml(&tmp, "foo.yaml", "id: foo\n");
    cmd(&tmp)
        .arg("install")
        .arg(&foo_lower_path)
        .assert()
        .failure()
        .stderr(predicate::str::contains("collides case-insensitively"));
}

#[skuld::test]
fn install_start_flag_rejects_test_skip_scm_combo() {
    // `--start` requires real SCM. Under the WSM_TEST_SKIP_SCM test escape
    // hatch (which `cmd()` sets), it must fail loudly rather than silently
    // doing nothing.
    let tmp = TempDir::new().unwrap();
    let yaml_path = write_yaml(&tmp, "svc.yaml", "id: svc\n");

    cmd(&tmp)
        .args(["install", "--start"])
        .arg(&yaml_path)
        .assert()
        .failure()
        .stderr(predicate::str::contains("--start"));
}
