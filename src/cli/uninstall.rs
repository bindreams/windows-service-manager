use anyhow::{Result, bail};
use clap::Args;

use crate::cli::GlobalOpts;

#[derive(Args)]
pub struct UninstallArgs {
    /// Uninstall every service whose id starts with this prefix.
    /// Mainly intended for cleaning up `wsm-test-*` stragglers; mutually exclusive with `subject`.
    #[arg(long, conflicts_with = "subject")]
    pub prefix: Option<String>,

    /// Service id, or path to a YAML config (the `id` field is read from the file).
    #[arg(required_unless_present = "prefix")]
    pub subject: Option<String>,
}

pub fn run(_args: UninstallArgs, _opts: &GlobalOpts) -> Result<()> {
    bail!("uninstall: not yet implemented")
}
