use anyhow::{Result, bail};
use clap::Args;

use crate::cli::GlobalOpts;

#[derive(Args)]
pub struct ListArgs {}

pub fn run(_args: ListArgs, _opts: &GlobalOpts) -> Result<()> {
    bail!("list: not yet implemented")
}
