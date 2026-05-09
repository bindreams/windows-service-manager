use anyhow::{Context, Result, bail};
use clap::Args;

use crate::cli::GlobalOpts;
use crate::cli::scm_fields::ScmFields;
use crate::cli::subject;
use crate::config::validator;
use crate::index::Index;
use crate::service::scm;

#[derive(Args)]
pub struct ApplyArgs {
    /// Service id, or path to a YAML config.
    pub subject: String,
}

pub fn run(args: ApplyArgs, opts: &GlobalOpts) -> Result<()> {
    let id = subject::resolve(&args.subject)?;
    let index = Index::from_env();

    if !index.is_installed(&id) {
        bail!("service {id:?} is not installed");
    }

    let _lock = index.lock(&id)?;

    let config_yaml = index.read_config(&id)?;
    let applied_yaml = index.read_applied(&id).unwrap_or_default();

    if config_yaml == applied_yaml && index.detect_pending(&id)?.is_none() {
        if !opts.quiet {
            println!("{id}: no changes to apply");
        }
        return Ok(());
    }

    // Validate the new YAML before doing anything destructive.
    let value = validator::parse_yaml(&config_yaml)?;
    validator::validate_value(&value)?;

    for w in validator::collect_warnings(&value) {
        eprintln!("warning: {}: {}", w.path, w.message);
    }

    // Crash-safe two-phase apply (see plan decision #18):
    //   1. write_pending(config) — durable on disk before SCM mutation
    //   2. push to SCM via ChangeServiceConfig+...
    //   3. commit_pending — atomic rename pending.yaml -> applied.yaml
    index.write_pending(&id, &config_yaml)?;

    let scm_disabled = std::env::var_os("WSM_TEST_SKIP_SCM").is_some();
    if !scm_disabled {
        let manager = scm::open(false).context("opening SCM")?;
        let fields = ScmFields::from_yaml(&id, &value)?;
        scm::update_service(&manager, &fields.as_create_params())?;
    }

    index.commit_pending(&id)?;

    if !opts.quiet {
        println!("applied {id}");
    }
    Ok(())
}
