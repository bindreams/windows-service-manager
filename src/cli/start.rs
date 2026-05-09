use anyhow::{Context, Result};
use clap::Args;

use crate::cli::{GlobalOpts, subject};
use crate::service::scm;

#[derive(Args)]
pub struct StartArgs {
    /// Service id, or path to a YAML config.
    pub subject: String,
}

pub fn run(args: StartArgs, opts: &GlobalOpts) -> Result<()> {
    let id = subject::resolve(&args.subject)?;
    let manager = scm::open(false).context("opening SCM")?;
    scm::start_service(&manager, &id)?;
    if !opts.quiet {
        println!("started {id}");
    }
    Ok(())
}
