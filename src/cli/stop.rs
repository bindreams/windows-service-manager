use anyhow::{Context, Result};
use clap::Args;

use crate::cli::{GlobalOpts, subject};
use crate::service::scm;

#[derive(Args)]
pub struct StopArgs {
    /// Service id, or path to a YAML config.
    pub subject: String,
}

pub fn run(args: StopArgs, opts: &GlobalOpts) -> Result<()> {
    let id = subject::resolve(&args.subject)?;
    let manager = scm::open(false).context("opening SCM")?;
    let state = scm::stop_service(&manager, &id)?;
    if !opts.quiet {
        println!("stop requested for {id} (state now {state:?})");
    }
    Ok(())
}
