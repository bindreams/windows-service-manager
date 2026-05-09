use anyhow::{Result, bail};
use clap::Args;

use crate::cli::GlobalOpts;

#[derive(Args)]
pub struct DiffArgs {
    /// Service id, or path to a YAML config.
    pub subject: String,
}

pub fn run(_args: DiffArgs, _opts: &GlobalOpts) -> Result<()> {
    bail!("diff: not yet implemented")
}
