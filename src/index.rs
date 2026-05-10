//! On-disk layout of the wsm service index under `ProgramData`.
//!
//! ```text
//! <root>/
//! ├── services/
//! │   └── <id>/
//! │       ├── config.yaml     (current desired state — file or symlink)
//! │       ├── applied.yaml    (frozen snapshot at last successful install/apply)
//! │       ├── pending.yaml    (transient; only present mid-apply)
//! │       └── state.json      (wrapper-tracked runtime state — accessor only in v1)
//! ├── locks/
//! │   └── <id>.lock           (cross-process exclusive lock; lives outside
//! │                            services/<id>/ so uninstall does not delete it
//! │                            out from under a concurrent locker)
//! └── logs/
//!     └── wsm.log
//! ```
//!
//! The atomic apply protocol is two-phase from the index's perspective:
//! callers `write_pending(id, new_yaml)`, perform whatever side effects must
//! be made durable simultaneously (e.g., SCM `ChangeServiceConfig*`), then
//! `commit_pending(id)`. Any operation that touches `<id>` should call
//! `detect_pending(id)` first so an interrupted apply can be reconciled by
//! the caller (which has the context to decide whether the in-flight change
//! made it to SCM).
//!
//! `commit_pending` `fsync`s the pending file before renaming it over
//! `applied.yaml`. The rename uses `std::fs::rename`, which on Windows since
//! Rust 1.5 is `MoveFileExW(MOVEFILE_REPLACE_EXISTING)` — atomic at the
//! directory-entry level. If a concurrent reader holds `applied.yaml` open,
//! the rename fails with `ERROR_SHARING_VIOLATION`; readers should hold the
//! per-id `lock()` if they need a consistent view across multiple files.
//!
//! Locks for the same `<id>` are mediated by `LockFileEx`/`fs4` — works
//! across processes; in-process the kernel locks per-handle, so two threads
//! that both `Index::new(root)` and `lock(id)` will mutually exclude.
//!
//! TODOs surfaced by review and not yet closed:
//! - A high-level reconciliation helper that combines `lock + detect_pending
//!   + caller-supplied resolution`. The current API leaves orchestration
//!   to the caller; an opinionated helper that takes a closure for the
//!   resolution step would reduce boilerplate but raises a design question
//!   (what's the right SCM-side check?) that is not v1-blocking.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use fs4::fs_std::FileExt as _;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramData, SHGetKnownFolderPath};

const SERVICES_DIR: &str = "services";
const LOCKS_DIR: &str = "locks";
const CONFIG_FILE: &str = "config.yaml";
const APPLIED_FILE: &str = "applied.yaml";
const PENDING_FILE: &str = "pending.yaml";
const STATE_FILE: &str = "state.json";

/// Root of the wsm index. Conventionally `C:\ProgramData\wsm`.
#[derive(Debug, Clone)]
pub struct Index {
    root: PathBuf,
}

impl Index {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Locate the index from the environment.
    ///
    /// Resolution order:
    /// 1. `WSM_INDEX_ROOT`, if set, is used verbatim. Intended for integration
    ///    tests pointing at a tempdir, but also usable in production for
    ///    administrators who want the index outside `ProgramData`.
    /// 2. `SHGetKnownFolderPath(FOLDERID_ProgramData)` — the Win32-canonical
    ///    way to find ProgramData. Not subject to env var redirection.
    /// 3. `C:\ProgramData\wsm` as the final fallback if the SHGet call fails.
    pub fn from_env() -> Self {
        if let Some(override_path) = std::env::var_os("WSM_INDEX_ROOT") {
            return Self::new(PathBuf::from(override_path));
        }
        let base = known_folder_program_data()
            .unwrap_or_else(|| PathBuf::from("C:\\ProgramData"));
        Self::new(base.join("wsm"))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn services_dir(&self) -> PathBuf {
        self.root.join(SERVICES_DIR)
    }
    pub fn locks_dir(&self) -> PathBuf {
        self.root.join(LOCKS_DIR)
    }
    pub fn service_dir(&self, id: &str) -> PathBuf {
        self.services_dir().join(id)
    }
    pub fn config_path(&self, id: &str) -> PathBuf {
        self.service_dir(id).join(CONFIG_FILE)
    }
    pub fn applied_path(&self, id: &str) -> PathBuf {
        self.service_dir(id).join(APPLIED_FILE)
    }
    pub fn pending_path(&self, id: &str) -> PathBuf {
        self.service_dir(id).join(PENDING_FILE)
    }
    pub fn state_path(&self, id: &str) -> PathBuf {
        self.service_dir(id).join(STATE_FILE)
    }
    pub fn lock_path(&self, id: &str) -> PathBuf {
        self.locks_dir().join(format!("{id}.lock"))
    }

    /// Returns true only if `<services>/<id>` exists, is a directory, and is
    /// not itself a symlink. (A bare symlink-to-dir at that location is
    /// treated as not-installed; would otherwise mask attempts to install.)
    pub fn is_installed(&self, id: &str) -> bool {
        let path = self.service_dir(id);
        match fs::symlink_metadata(&path) {
            Ok(meta) => meta.is_dir() && !meta.file_type().is_symlink(),
            Err(_) => false,
        }
    }

    /// IDs of all currently-installed services, lexicographically sorted.
    /// Returns an empty list if the services directory does not exist.
    /// Errors on a directory entry whose name is not valid UTF-8 (wsm IDs are
    /// ASCII per Decision #9; non-UTF-8 indicates corruption).
    pub fn list_ids(&self) -> Result<Vec<String>> {
        let dir = self.services_dir();
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut ids = Vec::new();
        for entry in fs::read_dir(&dir).with_context(|| format!("reading {}", dir.display()))? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let name = entry.file_name();
            let name_str = name.to_str().ok_or_else(|| {
                anyhow!(
                    "non-UTF-8 directory name in {}: {:?}",
                    dir.display(),
                    name
                )
            })?;
            ids.push(name_str.to_string());
        }
        ids.sort();
        Ok(ids)
    }

    /// Returns Some(existing_id) if `id` collides case-insensitively with an
    /// already-installed id (Decision #9). E.g., `Foo` collides with `foo`.
    fn case_insensitive_collision(&self, id: &str) -> Result<Option<String>> {
        let needle = id.to_ascii_lowercase();
        for installed in self.list_ids()? {
            if installed.eq_ignore_ascii_case(&needle) && installed != id {
                return Ok(Some(installed));
            }
        }
        Ok(None)
    }

    /// Place a freshly-installed service in the index. Holds the per-id lock
    /// for the duration so concurrent installs of the same `id` serialize.
    ///
    /// `yaml_text` is the YAML bytes to install. If `link_source` is `Some`,
    /// `config.yaml` is a Windows file symlink to `link_source` (made absolute
    /// via `std::path::absolute`, but *not* canonicalized — preserving the
    /// user-supplied path so future intermediate-symlink edits are honored).
    /// Otherwise the YAML is copied. In both cases `applied.yaml` is written
    /// as a frozen plain copy.
    ///
    /// Errors if the id is already installed (either exact match or
    /// case-insensitive collision against an existing entry). On any failure
    /// the partial directory is removed; cleanup errors are appended to the
    /// returned error context rather than masking the original.
    pub fn install_files(
        &self,
        id: &str,
        yaml_text: &str,
        link_source: Option<&Path>,
    ) -> Result<()> {
        let _lock = self.lock(id)?;

        // Order matters: check the case-insensitive collision *before* the
        // direct-existence check, so a `Foo`-vs-`foo` mismatch produces a
        // helpful message rather than the generic "already installed"
        // (NTFS resolves both names to the same directory on case-insensitive
        // volumes, so the direct-existence check would otherwise fire first).
        if let Some(existing) = self.case_insensitive_collision(id)? {
            bail!(
                "service id {id:?} collides case-insensitively with already-installed {existing:?}"
            );
        }
        if self.is_installed(id) {
            bail!("service {id:?} is already installed");
        }

        fs::create_dir_all(self.service_dir(id))
            .with_context(|| format!("creating {}", self.service_dir(id).display()))?;

        let do_install = || -> Result<()> {
            match link_source {
                Some(source) => {
                    let abs = std::path::absolute(source)
                        .with_context(|| format!("resolving {}", source.display()))?;
                    if !abs.is_file() {
                        bail!(
                            "link source {} is not an existing file",
                            abs.display()
                        );
                    }
                    create_file_symlink(&abs, &self.config_path(id))?;
                }
                None => {
                    fs::write(self.config_path(id), yaml_text)
                        .with_context(|| format!("writing {}", self.config_path(id).display()))?;
                }
            }
            fs::write(self.applied_path(id), yaml_text)
                .with_context(|| format!("writing {}", self.applied_path(id).display()))?;
            Ok(())
        };

        if let Err(err) = do_install() {
            if let Err(cleanup_err) = fs::remove_dir_all(self.service_dir(id)) {
                return Err(err.context(format!(
                    "additional error: failed to clean up partial install dir {}: {}",
                    self.service_dir(id).display(),
                    cleanup_err
                )));
            }
            return Err(err);
        }
        Ok(())
    }

    /// Remove the entire per-service directory. No-op if it does not exist.
    /// Holds the per-id lock so a concurrent install of the same id
    /// serializes after the uninstall completes. Lock files are kept under
    /// `locks/` and survive uninstalls.
    pub fn uninstall_files(&self, id: &str) -> Result<()> {
        let _lock = self.lock(id)?;
        let dir = self.service_dir(id);
        if !dir.exists() {
            return Ok(());
        }
        fs::remove_dir_all(&dir).with_context(|| format!("removing {}", dir.display()))
    }

    /// Read the current `config.yaml`. Follows symlinks.
    pub fn read_config(&self, id: &str) -> Result<String> {
        let path = self.config_path(id);
        fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))
    }

    /// Read the snapshot at last successful install/apply.
    pub fn read_applied(&self, id: &str) -> Result<String> {
        let path = self.applied_path(id);
        fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))
    }

    /// Step 1 of the apply protocol: write the desired state to `pending.yaml`.
    /// `fsync`s the file before returning. Caller then performs side effects
    /// (e.g., SCM `ChangeServiceConfig*`) and finishes with `commit_pending`.
    pub fn write_pending(&self, id: &str, new_yaml_text: &str) -> Result<()> {
        if !self.is_installed(id) {
            bail!("service {id:?} is not installed");
        }
        let path = self.pending_path(id);
        let mut file = File::create(&path).with_context(|| format!("creating {}", path.display()))?;
        std::io::Write::write_all(&mut file, new_yaml_text.as_bytes())
            .with_context(|| format!("writing {}", path.display()))?;
        file.sync_all()
            .with_context(|| format!("fsync {}", path.display()))?;
        Ok(())
    }

    /// Step 2 of the apply protocol: rename `pending.yaml` over
    /// `applied.yaml`. On Windows this uses `MoveFileExW(MOVEFILE_REPLACE_EXISTING)`,
    /// atomic at the directory-entry level. After the rename completes the
    /// caller's apply is durably committed.
    pub fn commit_pending(&self, id: &str) -> Result<()> {
        let pending = self.pending_path(id);
        if !pending.exists() {
            bail!(
                "no pending apply for {id:?}; commit_pending called without a prior write_pending"
            );
        }
        let applied = self.applied_path(id);
        fs::rename(&pending, &applied).with_context(|| {
            format!(
                "renaming {} -> {}",
                pending.display(),
                applied.display()
            )
        })
    }

    /// If a previous apply was interrupted, returns the raw text of
    /// `pending.yaml` so the caller can decide how to reconcile (typically
    /// by inspecting whether the in-flight change made it to SCM).
    pub fn detect_pending(&self, id: &str) -> Result<Option<String>> {
        let path = self.pending_path(id);
        if !path.exists() {
            return Ok(None);
        }
        Ok(Some(
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?,
        ))
    }

    /// Discard a pending apply without committing it. Used when reconciliation
    /// determines the in-flight side effects did not happen and the apply
    /// should be retried from scratch.
    pub fn discard_pending(&self, id: &str) -> Result<()> {
        let path = self.pending_path(id);
        if !path.exists() {
            return Ok(());
        }
        fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))
    }

    /// Acquire an exclusive file lock for the service id. The lock file lives
    /// under `<root>/locks/<id>.lock` (outside `services/<id>/`), so it
    /// survives uninstall and serializes install/uninstall against
    /// concurrent ops on the same id. Released automatically on `Drop`.
    ///
    /// Note: there is a TOCTOU between any caller's `is_installed` check and
    /// the lock — another process can `uninstall` between the two. Callers
    /// should re-check `is_installed` *after* acquiring the lock.
    pub fn lock(&self, id: &str) -> Result<IndexLock> {
        let dir = self.locks_dir();
        fs::create_dir_all(&dir)
            .with_context(|| format!("creating locks dir {}", dir.display()))?;
        let path = self.lock_path(id);
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&path)
            .with_context(|| format!("opening lock file {}", path.display()))?;
        file.lock_exclusive()
            .with_context(|| format!("locking {}", path.display()))?;
        Ok(IndexLock { file })
    }
}

/// Per-service runtime state persisted in `<id>/state.json`. Held across
/// wrapper-process restarts so the on-failure retry counter doesn't reset
/// when SCM restarts `wsm.exe` itself (e.g., via SCM-level failure
/// actions). Forward-compatible: unknown fields are ignored on read.
#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct ServiceState {
    /// On-failure chain index. Incremented per non-zero child exit;
    /// reset to 0 after the child has run stably for `resetfailure`.
    #[serde(default)]
    pub retry_index: usize,
    /// PID of the wrapped child during its most recent spawn (or `None`
    /// before the first spawn / between spawns). Informational; the
    /// authoritative source for current PID is `try_wait` on the live handle.
    #[serde(default)]
    pub child_pid: Option<u32>,
    /// Cumulative count of times the wrapper has spawned the wrapped
    /// child for this id since install. Useful for `wsm status`.
    #[serde(default)]
    pub spawn_count: u64,
}

impl Index {
    /// Read `<id>/state.json`. Returns `ServiceState::default()` if the file
    /// does not exist. Errors only on present-but-malformed files.
    pub fn read_state(&self, id: &str) -> Result<ServiceState> {
        let path = self.state_path(id);
        match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text)
                .with_context(|| format!("parsing {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ServiceState::default()),
            Err(e) => Err(anyhow!("reading {}: {}", path.display(), e)),
        }
    }

    /// Write `<id>/state.json` atomically: write to `state.json.tmp`, then
    /// `MoveFileExW(MOVEFILE_REPLACE_EXISTING)`. Caller is responsible for
    /// holding the per-id `lock()` if exclusive access matters.
    pub fn write_state(&self, id: &str, state: &ServiceState) -> Result<()> {
        let path = self.state_path(id);
        let tmp = path.with_extension("json.tmp");
        let json = serde_json::to_string_pretty(state).context("serializing state.json")?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        fs::write(&tmp, &json).with_context(|| format!("writing {}", tmp.display()))?;
        fs::rename(&tmp, &path)
            .with_context(|| format!("renaming {} -> {}", tmp.display(), path.display()))
    }
}

/// RAII handle holding the exclusive file lock for one `<id>.lock` file.
/// Drop releases the lock.
#[derive(Debug)]
pub struct IndexLock {
    #[allow(dead_code)] // held for its lifetime; lock released by Drop
    file: File,
}

impl Drop for IndexLock {
    fn drop(&mut self) {
        let _ = fs4::fs_std::FileExt::unlock(&self.file);
    }
}

/// Resolve the canonical ProgramData directory via the Win32
/// `SHGetKnownFolderPath` API rather than reading the `ProgramData` env
/// var (which a hostile launcher can redirect). Returns `None` if the
/// API call fails for any reason, in which case callers fall back to a
/// hardcoded default.
fn known_folder_program_data() -> Option<PathBuf> {
    let mut ptr: *mut u16 = std::ptr::null_mut();
    let hr = unsafe {
        SHGetKnownFolderPath(
            &FOLDERID_ProgramData as *const _,
            0,
            std::ptr::null_mut(),
            &mut ptr,
        )
    };
    if hr != 0 || ptr.is_null() {
        // CoTaskMemFree on a null pointer is a no-op, but be defensive.
        if !ptr.is_null() {
            unsafe { CoTaskMemFree(ptr as _) };
        }
        return None;
    }
    let mut len = 0usize;
    while unsafe { *ptr.add(len) } != 0 {
        len += 1;
    }
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    let os_string = OsString::from_wide(slice);
    unsafe { CoTaskMemFree(ptr as _) };
    Some(PathBuf::from(os_string))
}

/// Create a Windows file symlink at `link` pointing to `target`. Requires
/// admin (or developer mode). Used by `install_files` when `--link` is set.
fn create_file_symlink(target: &Path, link: &Path) -> Result<()> {
    use std::os::windows::fs::symlink_file;
    symlink_file(target, link).map_err(|e| {
        anyhow!(
            "creating file symlink {} -> {}: {} (creating symlinks needs admin or Developer Mode)",
            link.display(),
            target.display(),
            e
        )
    })?;
    Ok(())
}

#[cfg(test)]
#[path = "index_tests.rs"]
mod index_tests;
