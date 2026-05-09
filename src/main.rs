// In test mode the bin's `main` becomes a skuld test runner; the regular
// CLI dispatch below is dead code in that build.
#![cfg_attr(test, allow(dead_code, unused_imports))]

use anyhow::Result;
use clap::Parser;

use wsm::cli::Cli;

#[cfg(not(test))]
fn main() -> Result<()> {
    Cli::parse().run()
}

#[cfg(test)]
fn main() {
    skuld::run_all();
}
