use anyhow::{Result, bail};
use clap::Args;

use crate::cli::GlobalOpts;

#[derive(Args)]
pub struct LogsArgs {
    /// Follow new output as it is appended.
    #[arg(short, long)]
    pub follow: bool,

    /// Show only the last N lines.
    #[arg(short = 'n', long = "lines")]
    pub lines: Option<usize>,

    /// Show wsm's own wrapper log instead of the wrapped child's stdout/stderr.
    #[arg(long)]
    pub wrapper: bool,

    /// Service id, or path to a YAML config.
    pub subject: String,
}

pub fn run(_args: LogsArgs, _opts: &GlobalOpts) -> Result<()> {
    bail!("logs: not yet implemented")
}
