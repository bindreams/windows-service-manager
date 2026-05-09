use std::path::Path;

use anyhow::{Context, Result, anyhow};
use clap::Args;

use crate::cli::GlobalOpts;
use crate::config::validator;
use crate::index::Index;
use crate::service::scm;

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

pub fn run(args: UninstallArgs, opts: &GlobalOpts) -> Result<()> {
    let index = Index::from_env();

    if let Some(prefix) = args.prefix {
        return uninstall_by_prefix(&index, &prefix, opts);
    }
    let subject = args
        .subject
        .as_deref()
        .ok_or_else(|| anyhow!("internal: subject was missing"))?;
    let id = resolve_id_from_subject(subject)?;
    uninstall_one(&index, &id, opts)
}

fn uninstall_one(index: &Index, id: &str, opts: &GlobalOpts) -> Result<()> {
    let installed_in_index = index.is_installed(id);

    let scm_disabled = std::env::var_os("WSM_TEST_SKIP_SCM").is_some();
    let scm_handle = if scm_disabled { None } else { scm::open(false).ok() };
    let registered_in_scm = scm_handle
        .as_ref()
        .map(|s| scm::service_exists(s, id))
        .unwrap_or(false);

    if !installed_in_index && !registered_in_scm {
        if !opts.quiet {
            println!("{id}: not installed");
        }
        return Ok(());
    }

    if let Some(ref scm_handle) = scm_handle {
        if registered_in_scm {
            let _ = scm::stop_service(scm_handle, id);
            scm::delete_service(scm_handle, id)
                .with_context(|| format!("DeleteService {id:?}"))?;
        }
    }
    if installed_in_index {
        index.uninstall_files(id)?;
    }

    if !opts.quiet {
        println!("uninstalled {id}");
    }
    Ok(())
}

fn uninstall_by_prefix(index: &Index, prefix: &str, opts: &GlobalOpts) -> Result<()> {
    let ids = index.list_ids().unwrap_or_default();
    let matches: Vec<String> = ids
        .into_iter()
        .filter(|id| id.starts_with(prefix))
        .collect();
    if matches.is_empty() {
        if !opts.quiet {
            println!("no services matching prefix {prefix:?}");
        }
        return Ok(());
    }
    for id in &matches {
        uninstall_one(index, id, opts)?;
    }
    Ok(())
}

/// `<id|path>` resolution: if `subject` looks like an existing file path, read
/// its YAML and extract the `id` field; otherwise use it verbatim as the id.
fn resolve_id_from_subject(subject: &str) -> Result<String> {
    let path = Path::new(subject);
    if path.is_file() {
        let yaml = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        let value = validator::parse_yaml(&yaml)?;
        let id = value
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                anyhow!(
                    "YAML at {} is missing the required `id` field",
                    path.display()
                )
            })?;
        Ok(id.to_string())
    } else {
        Ok(subject.to_string())
    }
}
