use anyhow::{Result, bail};
use clap::Args;

use crate::cli::GlobalOpts;

#[derive(Args)]
pub struct StartArgs {
    /// Service id, or path to a YAML config.
    pub subject: String,
}

pub fn run(_args: StartArgs, _opts: &GlobalOpts) -> Result<()> {
    bail!("start: not yet implemented")
}
