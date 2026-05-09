use anyhow::Result;
use clap::Parser;

use wsm::cli::Cli;

fn main() -> Result<()> {
    Cli::parse().run()
}
