use std::fs;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use tempfile::TempDir;

use super::Index;

fn fixture() -> (TempDir, Index) {
    let tmp = TempDir::new().expect("tempdir");
    let idx = Index::new(tmp.path().to_path_buf());
    (tmp, idx)
}

// Path layout =====

#[skuld::test]
fn paths_compose_under_root() {
    let (_tmp, idx) = fixture();
    assert_eq!(idx.services_dir(), idx.root().join("services"));
    assert_eq!(idx.locks_dir(), idx.root().join("locks"));
    assert_eq!(idx.logs_dir(), idx.root().join("logs"));
    assert_eq!(
        idx.config_path("foo"),
        idx.root().join("services").join("foo").join("config.yaml")
    );
    assert_eq!(
        idx.applied_path("foo"),
        idx.root().join("services").join("foo").join("applied.yaml")
    );
    assert_eq!(
        idx.pending_path("foo"),
        idx.root().join("services").join("foo").join("pending.yaml")
    );
    assert_eq!(
        idx.state_path("foo"),
        idx.root().join("services").join("foo").join("state.json")
    );
    assert_eq!(
        idx.lock_path("foo"),
        idx.root().join("locks").join("foo.lock")
    );
}

// Listing =====

#[skuld::test]
fn list_ids_empty_when_nothing_installed() {
    let (_tmp, idx) = fixture();
    assert!(idx.list_ids().unwrap().is_empty());
}

#[skuld::test]
fn list_ids_returns_sorted_ids() {
    let (_tmp, idx) = fixture();
    idx.install_files("zeta", "id: zeta\n", None).unwrap();
    idx.install_files("alpha", "id: alpha\n", None).unwrap();
    idx.install_files("mid", "id: mid\n", None).unwrap();
    assert_eq!(idx.list_ids().unwrap(), vec!["alpha", "mid", "zeta"]);
}

#[skuld::test]
fn list_ids_skips_files_in_services_dir() {
    let (_tmp, idx) = fixture();
    fs::create_dir_all(idx.services_dir()).unwrap();
    idx.install_files("real", "id: real\n", None).unwrap();
    fs::write(idx.services_dir().join("stray.txt"), "ignored").unwrap();
    assert_eq!(idx.list_ids().unwrap(), vec!["real"]);
}

// Install / uninstall =====

#[skuld::test]
fn install_creates_dir_with_config_and_applied() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();

    assert!(idx.is_installed("foo"));
    assert_eq!(idx.read_config("foo").unwrap(), "id: foo\n");
    assert_eq!(idx.read_applied("foo").unwrap(), "id: foo\n");
}

#[skuld::test]
fn install_rejects_existing_id() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();
    let err = idx
        .install_files("foo", "id: foo\nname: Foo\n", None)
        .unwrap_err()
        .to_string();
    assert!(err.contains("already installed"), "got: {err}");
}

#[skuld::test]
fn install_rejects_case_insensitive_collision() {
    let (_tmp, idx) = fixture();
    idx.install_files("Foo", "id: Foo\n", None).unwrap();
    let err = idx
        .install_files("foo", "id: foo\n", None)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("collides case-insensitively") || err.contains("Foo"),
        "got: {err}"
    );
}

#[skuld::test]
fn uninstall_removes_dir() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();
    assert!(idx.is_installed("foo"));
    idx.uninstall_files("foo").unwrap();
    assert!(!idx.is_installed("foo"));
}

#[skuld::test]
fn uninstall_is_idempotent() {
    let (_tmp, idx) = fixture();
    idx.uninstall_files("never-installed").unwrap();
}

#[skuld::test]
fn uninstall_preserves_lock_file() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();
    let _l = idx.lock("foo").unwrap();
    drop(_l);
    assert!(idx.lock_path("foo").exists());

    idx.uninstall_files("foo").unwrap();

    // Lock file lives outside services/<id>/, so uninstall does not delete it.
    // A subsequent install can reuse it without race.
    assert!(idx.lock_path("foo").exists());
}

#[skuld::test]
fn install_rollback_on_failure_uses_tmp_path() {
    // Provide a link source that does not exist as a *file*. install_files
    // must reject it AND clean up the partial directory so the next install
    // does not see "already installed".
    let (tmp, idx) = fixture();
    let bogus = tmp.path().join("does-not-exist.yaml");

    let err = idx
        .install_files("foo", "id: foo\n", Some(&bogus))
        .unwrap_err();
    let _ = err;

    assert!(
        !idx.is_installed("foo"),
        "partial dir should have been cleaned up after install failure"
    );
}

// Atomic apply =====

#[skuld::test]
fn write_pending_then_commit_updates_applied() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();

    idx.write_pending("foo", "id: foo\nname: Foo\n").unwrap();
    assert_eq!(
        idx.detect_pending("foo").unwrap().as_deref(),
        Some("id: foo\nname: Foo\n")
    );
    assert_eq!(idx.read_applied("foo").unwrap(), "id: foo\n");

    idx.commit_pending("foo").unwrap();
    assert!(idx.detect_pending("foo").unwrap().is_none());
    assert_eq!(idx.read_applied("foo").unwrap(), "id: foo\nname: Foo\n");
}

#[skuld::test]
fn commit_pending_overwrites_existing_applied() {
    // Belt-and-suspenders: even after a prior commit, a new write+commit
    // cycle must produce the new content (not silently leave the old).
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "v: 1\n", None).unwrap();
    idx.write_pending("foo", "v: 2\n").unwrap();
    idx.commit_pending("foo").unwrap();
    assert_eq!(idx.read_applied("foo").unwrap(), "v: 2\n");

    idx.write_pending("foo", "v: 3\n").unwrap();
    idx.commit_pending("foo").unwrap();
    assert_eq!(idx.read_applied("foo").unwrap(), "v: 3\n");
}

#[skuld::test]
fn detect_pending_finds_interrupted_apply() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();
    idx.write_pending("foo", "id: foo\nname: Pending\n").unwrap();

    // Imagine the process crashes here. The next operation observes pending.
    assert_eq!(
        idx.detect_pending("foo").unwrap().as_deref(),
        Some("id: foo\nname: Pending\n")
    );
    // applied.yaml is still the original.
    assert_eq!(idx.read_applied("foo").unwrap(), "id: foo\n");
}

#[skuld::test]
fn interrupted_commit_can_be_resumed() {
    // Simulate the scenario: pending.yaml exists alongside applied.yaml.
    // The reconciliation code path is a caller responsibility, but the
    // index's lower-level operations must each work independently.
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "v: 1\n", None).unwrap();
    idx.write_pending("foo", "v: 2\n").unwrap();
    // Both files now exist.
    assert!(idx.pending_path("foo").exists());
    assert!(idx.applied_path("foo").exists());

    // Caller chooses to complete the apply.
    idx.commit_pending("foo").unwrap();
    assert!(!idx.pending_path("foo").exists());
    assert_eq!(idx.read_applied("foo").unwrap(), "v: 2\n");
}

#[skuld::test]
fn discard_pending_clears_interrupted_apply() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();
    idx.write_pending("foo", "id: foo\nname: Pending\n").unwrap();

    idx.discard_pending("foo").unwrap();

    assert!(idx.detect_pending("foo").unwrap().is_none());
    assert_eq!(idx.read_applied("foo").unwrap(), "id: foo\n");
}

#[skuld::test]
fn discard_pending_when_none_present_is_noop() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();
    idx.discard_pending("foo").unwrap();
}

#[skuld::test]
fn write_pending_errors_when_not_installed() {
    let (_tmp, idx) = fixture();
    let err = idx
        .write_pending("nope", "id: nope\n")
        .unwrap_err()
        .to_string();
    assert!(err.contains("not installed"), "got: {err}");
}

#[skuld::test]
fn commit_pending_errors_without_a_prior_write() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();
    let err = idx.commit_pending("foo").unwrap_err().to_string();
    assert!(err.contains("no pending apply"), "got: {err}");
}

// Locking =====

#[skuld::test]
fn lock_blocks_concurrent_holders() {
    // We use channel signaling rather than sleep-for-sync. The flow:
    //   - main: hold lock1
    //   - thread: signal "about to lock", attempt to lock, signal "got lock"
    //   - main: receive "about to lock"
    //   - main: assert that "got lock" has NOT arrived (recv_timeout)
    //   - main: drop lock1
    //   - main: receive "got lock"
    let (tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();

    let first = idx.lock("foo").expect("first lock");

    let (tx, rx) = mpsc::channel::<&'static str>();
    let root = tmp.path().to_path_buf();
    let handle = thread::spawn(move || {
        let idx2 = Index::new(root);
        tx.send("about to lock").unwrap();
        let _l = idx2.lock("foo").expect("second lock");
        tx.send("got lock").unwrap();
    });

    assert_eq!(rx.recv().unwrap(), "about to lock");

    // While we still hold `first`, the second thread's lock attempt MUST be
    // blocked. Verify by checking the channel is empty for a short window.
    // This is not sleep-for-synchronization: we are testing absence-of-progress
    // (a real assertion) rather than waiting for a known event.
    assert!(
        rx.recv_timeout(Duration::from_millis(150)).is_err(),
        "second thread should still be blocked on the lock"
    );

    drop(first);

    assert_eq!(
        rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        "got lock",
        "second thread should acquire promptly after the lock is released"
    );
    handle.join().unwrap();
}

#[skuld::test]
fn lock_does_not_require_install() {
    // Per the new design, install/uninstall both take the lock, so locks must
    // be acquirable on an id that has not yet been installed.
    let (_tmp, idx) = fixture();
    let _l = idx.lock("not-yet-installed").unwrap();
}

#[skuld::test]
fn lock_creates_lock_file_under_locks_dir() {
    let (_tmp, idx) = fixture();
    assert!(!idx.lock_path("foo").exists());
    let _l = idx.lock("foo").unwrap();
    assert!(idx.lock_path("foo").exists());
    assert!(idx.locks_dir().exists());
}

// state.json =====

#[skuld::test]
fn read_state_returns_default_when_missing() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();
    let state = idx.read_state("foo").unwrap();
    assert_eq!(state.retry_index, 0);
    assert_eq!(state.spawn_count, 0);
    assert!(state.child_pid.is_none());
}

#[skuld::test]
fn write_then_read_state_round_trips() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();

    let state = super::ServiceState {
        retry_index: 3,
        child_pid: Some(1234),
        spawn_count: 7,
    };
    idx.write_state("foo", &state).unwrap();

    let loaded = idx.read_state("foo").unwrap();
    assert_eq!(loaded.retry_index, 3);
    assert_eq!(loaded.child_pid, Some(1234));
    assert_eq!(loaded.spawn_count, 7);
}

#[skuld::test]
fn read_state_tolerates_extra_unknown_fields() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();

    // Hand-craft a state.json with future fields the current struct doesn't
    // know about. Forward compatibility means we ignore them, not error.
    std::fs::write(
        idx.state_path("foo"),
        r#"{"retry_index": 2, "future_field": "ignored"}"#,
    )
    .unwrap();

    let state = idx.read_state("foo").unwrap();
    assert_eq!(state.retry_index, 2);
}

#[skuld::test]
fn write_state_is_atomic_via_rename() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();

    idx.write_state(
        "foo",
        &super::ServiceState {
            retry_index: 1,
            child_pid: None,
            spawn_count: 0,
        },
    )
    .unwrap();

    // The .tmp file should have been renamed away after a successful write.
    let tmp = idx.state_path("foo").with_extension("json.tmp");
    assert!(!tmp.exists(), "stray pending state.json.tmp should be gone");
}

// Linked install (symlink) — requires admin or Developer Mode =====

#[skuld::test]
#[ignore = "requires SeCreateSymbolicLinkPrivilege (admin or Developer Mode); enable with: cargo test -- --ignored link_install"]
fn link_install_creates_a_symlink() {
    let (_tmp_idx, idx) = fixture();
    let source_dir = TempDir::new().expect("tempdir");
    let source = source_dir.path().join("svc.yaml");
    fs::write(&source, "id: linked\n").unwrap();

    idx.install_files("linked", "id: linked\n", Some(&source))
        .expect("link install");

    let symlink_meta = fs::symlink_metadata(idx.config_path("linked")).unwrap();
    assert!(
        symlink_meta.file_type().is_symlink(),
        "config.yaml should be a symlink in --link mode"
    );
}
