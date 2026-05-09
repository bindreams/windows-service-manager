use anyhow::{Result, bail};
use clap::Args;

use crate::cli::GlobalOpts;

#[derive(Args)]
pub struct RunArgs {
    /// Service id whose YAML config should be loaded from the central index.
    pub id: String,
}

pub fn run(_args: RunArgs, _opts: &GlobalOpts) -> Result<()> {
    bail!("run: not yet implemented")
}
