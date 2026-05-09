use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Args;

use crate::cli::GlobalOpts;
use crate::config::validator;

#[derive(Args)]
pub struct ValidateArgs {
    /// Path to the YAML config file.
    pub path: PathBuf,
}

pub fn run(args: ValidateArgs, opts: &GlobalOpts) -> Result<()> {
    let yaml = std::fs::read_to_string(&args.path)
        .with_context(|| format!("failed to read {}", args.path.display()))?;
    validator::validate_yaml(&yaml)?;
    if !opts.quiet {
        println!("{}: OK", args.path.display());
    }
    Ok(())
}
