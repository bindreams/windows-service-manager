use anyhow::{Context, Result};
use clap::Args;

use crate::cli::GlobalOpts;
use crate::service::wrapper;

#[derive(Args)]
pub struct RunArgs {
    /// Service id whose YAML config should be loaded from the central index.
    pub id: String,
}

pub fn run(args: RunArgs, _opts: &GlobalOpts) -> Result<()> {
    wrapper::dispatch(args.id).context(
        "service dispatcher failed; `wsm run` is meant to be invoked by SCM, \
         not run directly from a terminal",
    )?;
    Ok(())
}
