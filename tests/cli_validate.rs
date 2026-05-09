//! End-to-end test for the `wsm validate` subcommand. Drives the binary
//! against the YAML fixtures in `tests/fixtures/` to lock in the contract
//! between schema, validator, and CLI.

use assert_cmd::Command;
use predicates::prelude::*;

fn main() {
    skuld::run_all();
}

fn cmd() -> Command {
    Command::cargo_bin("wsm").expect("wsm binary should be built by cargo test")
}

#[skuld::test]
fn validate_accepts_valid_minimal_fixture() {
    cmd()
        .args(["validate", "tests/fixtures/valid-minimal.yaml"])
        .assert()
        .success()
        .stdout(predicate::str::contains("OK"));
}

#[skuld::test]
fn validate_rejects_invalid_id_fixture() {
    cmd()
        .args(["validate", "tests/fixtures/invalid-bad-id.yaml"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("does not match"));
}

#[skuld::test]
fn validate_quiet_suppresses_ok_line() {
    cmd()
        .args(["--quiet", "validate", "tests/fixtures/valid-minimal.yaml"])
        .assert()
        .success()
        .stdout(predicate::str::is_empty());
}

#[skuld::test]
fn validate_emits_warnings_for_unimplemented_fields() {
    cmd()
        .args(["validate", "tests/fixtures/valid-with-warnings.yaml"])
        .assert()
        .success()
        .stdout(predicate::str::contains("OK"))
        .stderr(predicate::str::contains("/priority"))
        .stderr(predicate::str::contains("/interactive"))
        .stderr(predicate::str::contains("/beeponshutdown"))
        .stderr(predicate::str::contains("/prestart"))
        .stderr(predicate::str::contains("not implemented"));
}

#[skuld::test]
fn validate_with_nonexistent_file_fails() {
    cmd()
        .args(["validate", "tests/fixtures/does-not-exist.yaml"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("failed to read"));
}

#[skuld::test]
fn uninstall_rejects_empty_prefix() {
    cmd()
        .args(["uninstall", "--prefix", ""])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "must not be empty",
        ));
}

#[skuld::test]
fn quiet_and_verbose_are_mutually_exclusive() {
    cmd()
        .args(["-q", "-v", "list"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("cannot be used"));
}
