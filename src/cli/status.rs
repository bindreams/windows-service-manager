use anyhow::{Context, Result};
use clap::Args;

use crate::cli::{GlobalOpts, subject};
use crate::index::Index;
use crate::service::scm;

#[derive(Args)]
pub struct StatusArgs {
    /// Service id, or path to a YAML config.
    pub subject: String,
}

pub fn run(args: StatusArgs, opts: &GlobalOpts) -> Result<()> {
    let id = subject::resolve(&args.subject)?;

    let index = Index::from_env();
    let installed_in_index = index.is_installed(&id);

    let scm_disabled = std::env::var_os("WSM_TEST_SKIP_SCM").is_some();
    let scm_state: Option<String> = if scm_disabled {
        None
    } else {
        let manager = scm::open(false).context("opening SCM")?;
        if scm::service_exists(&manager, &id) {
            Some(format!("{:?}", scm::query_state(&manager, &id)?))
        } else {
            Some("not registered".to_string())
        }
    };

    if opts.json {
        let payload = serde_json::json!({
            "wsm_version": 1,
            "command": "status",
            "data": {
                "id": id,
                "installed_in_index": installed_in_index,
                "scm_state": scm_state,
            },
        });
        println!("{}", serde_json::to_string(&payload)?);
    } else {
        println!("id: {id}");
        println!(
            "index: {}",
            if installed_in_index {
                "installed"
            } else {
                "absent"
            }
        );
        if let Some(state) = scm_state {
            println!("scm:   {state}");
        } else {
            println!("scm:   (skipped: WSM_TEST_SKIP_SCM)");
        }
    }

    Ok(())
}
