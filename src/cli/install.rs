use std::path::PathBuf;

use anyhow::{Context, Result, anyhow, bail};
use clap::Args;
use windows_service::service::ServiceStartType;

use crate::cli::GlobalOpts;
use crate::config::validator;
use crate::index::Index;
use crate::service::scm;

#[derive(Args)]
pub struct InstallArgs {
    /// Symlink the central index entry to the original YAML rather than copying it.
    /// Edits to the original file are picked up on the next service start.
    #[arg(short, long)]
    pub link: bool,

    /// If a service with this id is already installed, uninstall it first and replace it.
    /// Destroys the SCM service handle, ACLs, and wrapper-tracked history.
    #[arg(long)]
    pub force: bool,

    /// Start the service after installing.
    #[arg(long)]
    pub start: bool,

    /// Path to the YAML config file.
    pub path: PathBuf,
}

pub fn run(args: InstallArgs, opts: &GlobalOpts) -> Result<()> {
    let yaml = std::fs::read_to_string(&args.path)
        .with_context(|| format!("failed to read {}", args.path.display()))?;

    let value = validator::parse_yaml(&yaml)?;
    validator::validate_value(&value)?;

    let id = value
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("YAML at {} is missing the required `id` field", args.path.display()))?
        .to_string();

    for w in validator::collect_warnings(&value) {
        eprintln!("warning: {}: {}", w.path, w.message);
    }

    let index = Index::from_env();

    // For --force: clean up both SCM (if registered) and the index. Two
    // separate operations since each takes its own lock; a concurrent install
    // could win between them, in which case our subsequent install fails
    // with "already installed" and the user retries.
    if args.force {
        if index.is_installed(&id) {
            index.uninstall_files(&id)?;
        }
        if let Ok(scm) = scm::open(true) {
            if scm::service_exists(&scm, &id) {
                let _ = scm::stop_service(&scm, &id);
                let _ = scm::delete_service(&scm, &id);
            }
        }
    }

    // Install the file-side of things first; the rollback story is simpler
    // (delete the dir we just created) than rolling back a half-created SCM
    // service. If SCM creation later fails we remove the index entry to
    // restore the precondition for a retry.
    let link_source: Option<&std::path::Path> = if args.link { Some(&args.path) } else { None };
    index.install_files(&id, &yaml, link_source)?;

    // Register with SCM unless the test escape hatch is set.
    if std::env::var_os("WSM_TEST_SKIP_SCM").is_none() {
        let result = register_with_scm(&id, &value);
        if let Err(err) = result {
            let _ = index.uninstall_files(&id);
            return Err(err);
        }
    }

    if !opts.quiet {
        println!("installed {id}");
    }

    if args.start {
        if std::env::var_os("WSM_TEST_SKIP_SCM").is_some() {
            bail!("cannot honor --start when WSM_TEST_SKIP_SCM is set");
        }
        let manager = scm::open(false).context("opening SCM to start the freshly-installed service")?;
        scm::start_service(&manager, &id)?;
        if !opts.quiet {
            println!("started {id}");
        }
    }
    Ok(())
}

fn register_with_scm(id: &str, value: &serde_json::Value) -> Result<()> {
    let manager = scm::open(true).context(
        "opening SCM with CREATE_SERVICE access; \
         this requires the wsm process to be running with admin privileges",
    )?;

    let bin_path = std::env::current_exe().context("resolving wsm.exe path")?;

    let display_name = value
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(id)
        .to_string();
    let description = value.get("description").and_then(|v| v.as_str());
    let start_mode = value
        .get("startMode")
        .and_then(|v| v.as_str())
        .unwrap_or("Automatic");
    let start_type = match start_mode {
        "Automatic" => ServiceStartType::AutoStart,
        "Manual" => ServiceStartType::OnDemand,
        "Disabled" => ServiceStartType::Disabled,
        "Boot" => ServiceStartType::BootStart,
        "System" => ServiceStartType::SystemStart,
        _ => ServiceStartType::AutoStart, // schema validates the enum
    };
    let delayed_auto_start = value
        .get("delayedAutoStart")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    // Materialize dependencies as owned Strings so the &str slice we hand to
    // CreateParams below outlives the call.
    let depend_owned: Vec<String> = value
        .get("depend")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|d| d.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let depend: Vec<&str> = depend_owned.iter().map(String::as_str).collect();

    let account = value
        .get("serviceaccount")
        .and_then(|v| v.as_object())
        .and_then(|m| m.get("username"))
        .and_then(|v| v.as_str());
    let password = if account.is_some() {
        std::env::var("WSM_SERVICE_PASSWORD").ok()
    } else {
        None
    };

    let params = scm::CreateParams {
        id,
        display_name: &display_name,
        description,
        start_type,
        delayed_auto_start,
        depend,
        account_name: account,
        account_password: password.as_deref(),
        binary_path: bin_path,
        launch_args: vec!["run", id],
    };
    scm::create_service(&manager, &params)
}
