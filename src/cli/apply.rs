use anyhow::{Result, bail};
use clap::Args;

use crate::cli::GlobalOpts;

#[derive(Args)]
pub struct ApplyArgs {
    /// Service id, or path to a YAML config.
    pub subject: String,
}

pub fn run(_args: ApplyArgs, _opts: &GlobalOpts) -> Result<()> {
    bail!("apply: not yet implemented")
}
