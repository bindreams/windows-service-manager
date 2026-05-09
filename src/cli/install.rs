use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::Args;

use crate::cli::GlobalOpts;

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

pub fn run(_args: InstallArgs, _opts: &GlobalOpts) -> Result<()> {
    bail!("install: not yet implemented")
}
