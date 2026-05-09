use anyhow::{Result, bail};
use clap::Args;

use crate::cli::GlobalOpts;

#[derive(Args)]
pub struct UninstallArgs {
    /// Uninstall every service whose id starts with this prefix.
    /// Mainly intended for cleaning up `wsm-test-*` stragglers; mutually exclusive with `subject`.
    /// An empty prefix is rejected to avoid accidentally matching every wsm-managed service.
    #[arg(long, conflicts_with = "subject", value_parser = nonempty_prefix)]
    pub prefix: Option<String>,

    /// Service id, or path to a YAML config (the `id` field is read from the file).
    #[arg(required_unless_present = "prefix")]
    pub subject: Option<String>,
}

fn nonempty_prefix(value: &str) -> Result<String, String> {
    if value.is_empty() {
        Err("--prefix must not be empty (would match every wsm-managed service)".to_string())
    } else {
        Ok(value.to_string())
    }
}

pub fn run(_args: UninstallArgs, _opts: &GlobalOpts) -> Result<()> {
    bail!("uninstall: not yet implemented")
}
