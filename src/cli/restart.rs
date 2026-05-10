use std::time::Duration;

use anyhow::{Context, Result};
use clap::Args;
use windows_service::service::ServiceState;

use crate::cli::{GlobalOpts, subject};
use crate::service::scm;

#[derive(Args)]
pub struct RestartArgs {
    /// Service id, or path to a YAML config.
    pub subject: String,
}

pub fn run(args: RestartArgs, opts: &GlobalOpts) -> Result<()> {
    let id = subject::resolve(&args.subject)?;
    let manager = scm::open(false).context("opening SCM")?;

    // Stop first if running.
    let current = scm::query_state(&manager, &id)?;
    if current != ServiceState::Stopped {
        let _ = scm::stop_service(&manager, &id)?;
        scm::wait_for_state(
            &manager,
            &id,
            ServiceState::Stopped,
            Duration::from_secs(30),
        )
        .context("waiting for service to reach Stopped state before restart")?;
    }

    scm::start_service(&manager, &id)?;
    if !opts.quiet {
        println!("restarted {id}");
    }
    Ok(())
}
