use std::path::PathBuf;

use anyhow::{Context, Result, anyhow, bail};
use clap::Args;

use crate::cli::GlobalOpts;
use crate::config::validator;
use crate::index::Index;

#[derive(Args)]
pub struct InstallArgs {
    /// Symlink the central index entry to the original YAML rather than copying it.
    /// Edits to the original file are picked up on the next service start.
    #[arg(short, long)]
    pub link: bool,

    /// If a service with this id is already installed, uninstall it first and replace it.
    /// Destroys the SCM service handle, ACLs, and wrapper-tracked history.
    #[arg(long)]
    pub force: bool,

    /// Start the service after installing.
    #[arg(long)]
    pub start: bool,

    /// Path to the YAML config file.
    pub path: PathBuf,
}

pub fn run(args: InstallArgs, opts: &GlobalOpts) -> Result<()> {
    if args.start {
        bail!("--start requires SCM integration which is not yet implemented in v1");
    }

    let yaml = std::fs::read_to_string(&args.path)
        .with_context(|| format!("failed to read {}", args.path.display()))?;

    let value = validator::parse_yaml(&yaml)?;
    validator::validate_value(&value)?;

    let id = value
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("YAML at {} is missing the required `id` field", args.path.display()))?
        .to_string();

    for w in validator::collect_warnings(&value) {
        eprintln!("warning: {}: {}", w.path, w.message);
    }

    let index = Index::from_env();

    // For --force, uninstall the existing entry first. There is a brief window
    // between releasing the uninstall lock and acquiring the install lock in
    // which a concurrent install could win the race; the user would then see
    // "already installed" and retry. SCM-side ACL/handle preservation is
    // moot here (file-only install); the SCM-aware version will do this inside
    // a single SCM transaction once the SCM module lands.
    if args.force && index.is_installed(&id) {
        index.uninstall_files(&id)?;
    }

    let link_source: Option<&std::path::Path> = if args.link { Some(&args.path) } else { None };
    index.install_files(&id, &yaml, link_source)?;

    if !opts.quiet {
        println!("installed {id}");
    }

    Ok(())
}
