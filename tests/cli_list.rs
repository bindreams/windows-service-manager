//! End-to-end tests for `wsm list`.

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
    c
}

#[skuld::test]
fn list_empty_index_prints_nothing() {
    let tmp = TempDir::new().unwrap();
    cmd(&tmp)
        .arg("list")
        .assert()
        .success()
        .stdout(predicate::str::is_empty());
}

#[skuld::test]
fn list_prints_installed_services_sorted() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    idx.install_files("zeta", "id: zeta\n", None).unwrap();
    idx.install_files("alpha", "id: alpha\n", None).unwrap();
    idx.install_files("middle", "id: middle\n", None).unwrap();

    cmd(&tmp)
        .arg("list")
        .assert()
        .success()
        .stdout("alpha\nmiddle\nzeta\n");
}

#[skuld::test]
fn list_json_envelope() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());
    idx.install_files("foo", "id: foo\n", None).unwrap();
    idx.install_files("bar", "id: bar\n", None).unwrap();

    let out = cmd(&tmp)
        .args(["list", "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let v: serde_json::Value =
        serde_json::from_slice(&out).expect("--json output must be valid JSON");
    assert_eq!(v["wsm_version"], 1);
    assert_eq!(v["command"], "list");
    let data = v["data"].as_array().expect("data is an array");
    let ids: Vec<&str> = data.iter().filter_map(|v| v.as_str()).collect();
    assert_eq!(ids, vec!["bar", "foo"]);
}
