use anyhow::{Result, bail};
use clap::Args;

use crate::cli::GlobalOpts;

#[derive(Args)]
pub struct StatusArgs {
    /// Service id, or path to a YAML config.
    pub subject: String,
}

pub fn run(_args: StatusArgs, _opts: &GlobalOpts) -> Result<()> {
    bail!("status: not yet implemented")
}
