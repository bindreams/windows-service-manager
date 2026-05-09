use anyhow::{Context, Result, bail};
use clap::Args;
use similar::{ChangeTag, TextDiff};

use crate::cli::GlobalOpts;
use crate::cli::scm_fields::ScmFields;
use crate::cli::subject;
use crate::config::validator;
use crate::index::Index;
use crate::service::scm;

#[derive(Args)]
pub struct DiffArgs {
    /// Service id, or path to a YAML config.
    pub subject: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DriftEntry {
    pub field: &'static str,
    pub applied: String,
    pub live: String,
}

pub fn run(args: DiffArgs, opts: &GlobalOpts) -> Result<()> {
    let id = subject::resolve(&args.subject)?;
    let index = Index::from_env();

    if !index.is_installed(&id) {
        bail!("service {id:?} is not installed");
    }

    let config_yaml = index.read_config(&id)?;
    let applied_yaml = index.read_applied(&id)?;

    let pending_diff = if config_yaml == applied_yaml {
        String::new()
    } else {
        unified_diff(&applied_yaml, &config_yaml, "applied.yaml", "config.yaml")
    };

    let drift = if std::env::var_os("WSM_TEST_SKIP_SCM").is_some() {
        Vec::new()
    } else {
        compute_drift(&id, &applied_yaml)?
    };

    if opts.json {
        let payload = serde_json::json!({
            "wsm_version": 1,
            "command": "diff",
            "data": {
                "id": id,
                "pending": pending_diff,
                "drift": drift,
            },
        });
        println!("{}", serde_json::to_string(&payload)?);
        return Ok(());
    }

    if pending_diff.is_empty() && drift.is_empty() {
        if !opts.quiet {
            println!("{id}: no pending edits, no out-of-band drift");
        }
        return Ok(());
    }

    if !pending_diff.is_empty() {
        println!("Pending edits (config.yaml -> applied.yaml on next `wsm apply`):");
        for line in pending_diff.lines() {
            println!("  {line}");
        }
    }

    if !drift.is_empty() {
        if !pending_diff.is_empty() {
            println!();
        }
        println!("Out-of-band drift (someone edited the service via services.msc / sc.exe):");
        for entry in &drift {
            println!(
                "  {}: applied={:?}, live={:?}",
                entry.field, entry.applied, entry.live
            );
        }
    }

    Ok(())
}

fn unified_diff(old: &str, new: &str, old_label: &str, new_label: &str) -> String {
    let diff = TextDiff::from_lines(old, new);
    let mut out = String::new();
    out.push_str(&format!("--- {old_label}\n"));
    out.push_str(&format!("+++ {new_label}\n"));
    for change in diff.iter_all_changes() {
        let sign = match change.tag() {
            ChangeTag::Delete => '-',
            ChangeTag::Insert => '+',
            ChangeTag::Equal => ' ',
        };
        out.push_str(&format!("{sign}{}", change));
    }
    out
}

/// Subset of fields where SCM drift can be detected with the high-level
/// `windows-service` crate. `description` and `delayedAutoStart` are
/// settable but not queryable through the crate's safe API; their drift is
/// not detected in v1.
fn compute_drift(id: &str, applied_yaml: &str) -> Result<Vec<DriftEntry>> {
    let manager = scm::open(false).context("opening SCM")?;
    if !scm::service_exists(&manager, id) {
        return Ok(Vec::new());
    }

    let value = validator::parse_yaml(applied_yaml)?;
    let applied_fields = ScmFields::from_yaml(id, &value)?;

    let live = scm::query_full_config(&manager, id)?;

    let mut drift = Vec::new();

    if applied_fields.display_name != live.display_name {
        drift.push(DriftEntry {
            field: "displayName",
            applied: applied_fields.display_name.clone(),
            live: live.display_name.clone(),
        });
    }
    if applied_fields.start_type != live.start_type {
        drift.push(DriftEntry {
            field: "startMode",
            applied: format!("{:?}", applied_fields.start_type),
            live: format!("{:?}", live.start_type),
        });
    }
    if applied_fields.depend != live.depend {
        drift.push(DriftEntry {
            field: "depend",
            applied: format!("{:?}", applied_fields.depend),
            live: format!("{:?}", live.depend),
        });
    }
    if applied_fields.account_name.as_deref().unwrap_or("") != live.account_name {
        drift.push(DriftEntry {
            field: "serviceaccount.username",
            applied: applied_fields.account_name.unwrap_or_default(),
            live: live.account_name,
        });
    }

    Ok(drift)
}

