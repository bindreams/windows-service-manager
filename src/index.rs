//! On-disk layout of the wsm service index under `ProgramData`.
//!
//! ```text
//! <root>/
//! ├── services/
//! │   └── <id>/
//! │       ├── config.yaml     (current desired state — file or symlink)
//! │       ├── applied.yaml    (frozen snapshot at last successful install/apply)
//! │       ├── pending.yaml    (transient; only present mid-apply)
//! │       ├── state.json      (wrapper-tracked runtime state)
//! │       └── .lock           (exclusive file lock)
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

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use fs2::FileExt as _;

const SERVICES_DIR: &str = "services";
const LOGS_DIR: &str = "logs";
const CONFIG_FILE: &str = "config.yaml";
const APPLIED_FILE: &str = "applied.yaml";
const PENDING_FILE: &str = "pending.yaml";
const STATE_FILE: &str = "state.json";
const LOCK_FILE: &str = ".lock";

/// Root of the wsm index. Conventionally `C:\ProgramData\wsm`.
#[derive(Debug, Clone)]
pub struct Index {
    root: PathBuf,
}

impl Index {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// `%ProgramData%\wsm` on Windows; falls back to `C:\ProgramData\wsm` if the env var is unset.
    pub fn default_for_program_data() -> Self {
        let base = std::env::var_os("ProgramData")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:\\ProgramData"));
        Self::new(base.join("wsm"))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn services_dir(&self) -> PathBuf {
        self.root.join(SERVICES_DIR)
    }
    pub fn logs_dir(&self) -> PathBuf {
        self.root.join(LOGS_DIR)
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
        self.service_dir(id).join(LOCK_FILE)
    }

    pub fn is_installed(&self, id: &str) -> bool {
        self.service_dir(id).is_dir()
    }

    /// IDs of all currently-installed services, lexicographically sorted.
    /// Returns an empty list if the services directory does not exist.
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
            if let Some(name) = entry.file_name().to_str() {
                ids.push(name.to_string());
            }
        }
        ids.sort();
        Ok(ids)
    }

    /// Place a freshly-installed service in the index.
    ///
    /// `yaml_text` is the YAML bytes to install. If `link_source` is `Some`,
    /// `config.yaml` is a Windows file symlink to the original path (requires
    /// admin / `SeCreateSymbolicLinkPrivilege`); otherwise the YAML is copied.
    /// In both cases `applied.yaml` is written as a frozen plain copy.
    ///
    /// On any failure the partial directory is removed.
    pub fn install_files(
        &self,
        id: &str,
        yaml_text: &str,
        link_source: Option<&Path>,
    ) -> Result<()> {
        if self.is_installed(id) {
            bail!("service {id:?} is already installed");
        }
        fs::create_dir_all(self.service_dir(id))
            .with_context(|| format!("creating {}", self.service_dir(id).display()))?;

        let install = || -> Result<()> {
            match link_source {
                Some(source) => {
                    let abs = source
                        .canonicalize()
                        .with_context(|| format!("resolving {}", source.display()))?;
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

        if let Err(err) = install() {
            let _ = fs::remove_dir_all(self.service_dir(id));
            return Err(err);
        }
        Ok(())
    }

    /// Remove the entire per-service directory. No-op if it does not exist.
    pub fn uninstall_files(&self, id: &str) -> Result<()> {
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
    /// Caller then performs side effects (e.g., SCM `ChangeServiceConfig*`)
    /// and finishes with `commit_pending`.
    pub fn write_pending(&self, id: &str, new_yaml_text: &str) -> Result<()> {
        if !self.is_installed(id) {
            bail!("service {id:?} is not installed");
        }
        let path = self.pending_path(id);
        fs::write(&path, new_yaml_text).with_context(|| format!("writing {}", path.display()))
    }

    /// Step 2 of the apply protocol: atomically rename `pending.yaml` over
    /// `applied.yaml`. After this the apply is durably committed.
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

    /// Acquire an exclusive file lock on the service's `.lock`. Blocks while
    /// another process holds the lock. Released automatically on `Drop`.
    pub fn lock(&self, id: &str) -> Result<IndexLock> {
        if !self.is_installed(id) {
            bail!("service {id:?} is not installed; cannot acquire lock");
        }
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
        Ok(IndexLock { file: Some(file) })
    }
}

/// RAII handle holding the exclusive file lock for one `<id>/.lock` file.
/// Drop releases the lock.
#[derive(Debug)]
pub struct IndexLock {
    file: Option<File>,
}

impl Drop for IndexLock {
    fn drop(&mut self) {
        if let Some(f) = self.file.as_ref() {
            let _ = fs2::FileExt::unlock(f);
        }
    }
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
