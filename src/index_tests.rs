use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use tempfile::TempDir;

use super::Index;

fn fixture() -> (TempDir, Index) {
    let tmp = TempDir::new().expect("tempdir");
    let idx = Index::new(tmp.path().to_path_buf());
    (tmp, idx)
}

// Path layout =====

#[test]
fn paths_compose_under_root() {
    let (_tmp, idx) = fixture();
    assert_eq!(idx.services_dir(), idx.root().join("services"));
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
        idx.lock_path("foo"),
        idx.root().join("services").join("foo").join(".lock")
    );
}

// Listing =====

#[test]
fn list_ids_empty_when_nothing_installed() {
    let (_tmp, idx) = fixture();
    assert!(idx.list_ids().unwrap().is_empty());
}

#[test]
fn list_ids_returns_sorted_ids() {
    let (_tmp, idx) = fixture();
    idx.install_files("zeta", "id: zeta\n", None).unwrap();
    idx.install_files("alpha", "id: alpha\n", None).unwrap();
    idx.install_files("mid", "id: mid\n", None).unwrap();
    assert_eq!(idx.list_ids().unwrap(), vec!["alpha", "mid", "zeta"]);
}

// Install / uninstall =====

#[test]
fn install_creates_dir_with_config_and_applied() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();

    assert!(idx.is_installed("foo"));
    assert_eq!(idx.read_config("foo").unwrap(), "id: foo\n");
    assert_eq!(idx.read_applied("foo").unwrap(), "id: foo\n");
}

#[test]
fn install_rejects_existing_id() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();
    let err = idx
        .install_files("foo", "id: foo\nname: Foo\n", None)
        .unwrap_err()
        .to_string();
    assert!(err.contains("already installed"), "got: {err}");
}

#[test]
fn uninstall_removes_dir() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();
    assert!(idx.is_installed("foo"));
    idx.uninstall_files("foo").unwrap();
    assert!(!idx.is_installed("foo"));
}

#[test]
fn uninstall_is_idempotent() {
    let (_tmp, idx) = fixture();
    idx.uninstall_files("never-installed").unwrap();
}

// Atomic apply =====

#[test]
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

#[test]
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

#[test]
fn discard_pending_clears_interrupted_apply() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();
    idx.write_pending("foo", "id: foo\nname: Pending\n").unwrap();

    idx.discard_pending("foo").unwrap();

    assert!(idx.detect_pending("foo").unwrap().is_none());
    assert_eq!(idx.read_applied("foo").unwrap(), "id: foo\n");
}

#[test]
fn write_pending_errors_when_not_installed() {
    let (_tmp, idx) = fixture();
    let err = idx
        .write_pending("nope", "id: nope\n")
        .unwrap_err()
        .to_string();
    assert!(err.contains("not installed"), "got: {err}");
}

#[test]
fn commit_pending_errors_without_a_prior_write() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();
    let err = idx.commit_pending("foo").unwrap_err().to_string();
    assert!(err.contains("no pending apply"), "got: {err}");
}

#[test]
fn install_failure_rolls_back_partial_dir() {
    // Setting `link_source` to a path that does not exist makes install_files
    // fail at the symlink-source-resolution step. The partial directory must
    // be removed on failure so a subsequent install does not see "already
    // installed".
    let (_tmp, idx) = fixture();
    let err = idx
        .install_files("foo", "id: foo\n", Some("\\\\?\\C:\\definitely\\nonexistent\\path\\src.yaml".as_ref()))
        .unwrap_err();
    let _ = err;

    assert!(
        !idx.is_installed("foo"),
        "partial dir should have been cleaned up after install failure"
    );
}

// Locking =====

#[test]
fn lock_blocks_concurrent_holders() {
    let (tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();

    let first = idx.lock("foo").expect("first lock");

    // Spawn a thread to try to acquire the lock; it should block until we
    // drop `first`.
    let barrier = Arc::new(Barrier::new(2));
    let inner_acquired = Arc::new(AtomicBool::new(false));

    let root = tmp.path().to_path_buf();
    let barrier_clone = Arc::clone(&barrier);
    let inner_acquired_clone = Arc::clone(&inner_acquired);
    let handle = thread::spawn(move || {
        let idx2 = Index::new(root);
        barrier_clone.wait();
        let _l = idx2.lock("foo").expect("second lock");
        inner_acquired_clone.store(true, Ordering::SeqCst);
    });

    // Sync: thread is about to call lock. Wait long enough that we're sure
    // it's blocked, then drop our lock.
    barrier.wait();
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(200) {
        // Spin briefly so the second thread definitely reaches its lock call.
        thread::yield_now();
    }
    assert!(
        !inner_acquired.load(Ordering::SeqCst),
        "second thread should still be blocked on the lock"
    );

    drop(first);

    handle.join().unwrap();
    assert!(inner_acquired.load(Ordering::SeqCst));
}

#[test]
fn lock_errors_when_not_installed() {
    let (_tmp, idx) = fixture();
    let err = idx.lock("nope").unwrap_err().to_string();
    assert!(err.contains("not installed"), "got: {err}");
}

#[test]
fn lock_creates_lock_file_on_first_acquire() {
    let (_tmp, idx) = fixture();
    idx.install_files("foo", "id: foo\n", None).unwrap();
    assert!(!idx.lock_path("foo").exists());
    let _l = idx.lock("foo").unwrap();
    assert!(idx.lock_path("foo").exists());
}

// Linked install (symlink) — requires admin or Developer Mode =====

#[test]
fn link_install_creates_a_symlink() {
    // Skip on systems without symlink privilege; surface the privilege issue
    // as a normal test skip rather than a hard failure.
    let probe_dir = TempDir::new().expect("tempdir");
    let target = probe_dir.path().join("probe-target");
    let link = probe_dir.path().join("probe-link");
    fs::write(&target, "probe").unwrap();
    if std::os::windows::fs::symlink_file(&target, &link).is_err() {
        eprintln!("skipping link_install_creates_a_symlink: no symlink privilege");
        return;
    }

    let (tmp_idx_dir, idx) = fixture();
    let source_dir = TempDir::new().expect("tempdir");
    let source = source_dir.path().join("svc.yaml");
    fs::write(&source, "id: linked\n").unwrap();

    idx.install_files("linked", "id: linked\n", Some(&source))
        .expect("link install");

    let symlink_meta = fs::symlink_metadata(idx.config_path("linked")).unwrap();
    assert!(symlink_meta.file_type().is_symlink());
    let _ = tmp_idx_dir;
}
