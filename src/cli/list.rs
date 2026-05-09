use anyhow::Result;
use clap::Args;

use crate::cli::GlobalOpts;
use crate::index::Index;

#[derive(Args)]
pub struct ListArgs {}

pub fn run(_args: ListArgs, opts: &GlobalOpts) -> Result<()> {
    let index = Index::from_env();
    let ids = index.list_ids().unwrap_or_default();

    if opts.json {
        let payload = serde_json::json!({
            "wsm_version": 1,
            "command": "list",
            "data": ids,
        });
        println!("{}", serde_json::to_string(&payload)?);
    } else {
        for id in &ids {
            println!("{id}");
        }
    }

    Ok(())
}
