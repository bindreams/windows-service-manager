use anyhow::{Result, bail};
use clap::Args;

use crate::cli::GlobalOpts;

#[derive(Args)]
pub struct RestartArgs {
    /// Service id, or path to a YAML config.
    pub subject: String,
}

pub fn run(_args: RestartArgs, _opts: &GlobalOpts) -> Result<()> {
    bail!("restart: not yet implemented")
}
