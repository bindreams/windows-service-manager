//! `wsm run <id>` wrapper — the body that runs when SCM invokes the
//! wsm.exe binary as a service.
//!
//! v1 scope:
//! - Load YAML config from the index.
//! - Spawn the wrapped child with `executable`, `arguments`, `workingdirectory`,
//!   and `env` from the YAML.
//! - Redirect stdout and stderr to `<log.logpath>/<id>.out.log` /
//!   `<id>.err.log` (append mode).
//! - On SCM `Stop`, kill the child and report `Stopped`.
//!
//! Not yet implemented (separate commits planned):
//! - Job Object so the entire descendant process tree dies with the wrapper.
//! - `CREATE_NEW_PROCESS_GROUP` + `GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT)`
//!   for graceful stop instead of `TerminateProcess`.
//! - Targeted `WM_CLOSE` for GUI children.
//! - Wrapper-level on-failure chain (>3 actions, retry, reset window).
//! - `state.json` runtime persistence.
//! - Routing wrapper events to Event Log.
//!
//! Wait strategy: a polling loop checks `try_wait` every 50ms. CLAUDE.md
//! disfavors sleep-for-synchronization, but the alternative
//! (`WaitForMultipleObjects` on the child handle plus a Win32 stop event)
//! is significantly more unsafe code; v1 ships with the polling version
//! and a TODO to revisit. The 50ms cadence is well within SCM's ~30 s
//! stop-tolerance.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
    ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::{define_windows_service, service_dispatcher};

use crate::config::validator;
use crate::index::Index;
use crate::service::job_object::JobObject;

/// The id under which `wsm run <id>` was invoked. Set once by `dispatch`
/// before SCM spawns the service-main thread, read by `service_main`.
static SERVICE_ID: OnceLock<String> = OnceLock::new();

define_windows_service!(ffi_service_main, service_main);

fn service_main(_arguments: Vec<OsString>) {
    let Some(id) = SERVICE_ID.get().cloned() else {
        return;
    };
    if let Err(err) = serve(&id) {
        // SCM has the failure via SetServiceStatus; future commits route this
        // to the Event Log. For now, swallow.
        let _ = err;
    }
}

fn serve(id: &str) -> Result<()> {
    let index = Index::from_env();
    let yaml_text = index
        .read_config(id)
        .with_context(|| format!("loading config for service {id:?}"))?;
    let value = validator::parse_yaml(&yaml_text)?;
    validator::validate_value(&value)?;

    let plan = SpawnPlan::from_yaml(id, &value, &index)?;

    // Make sure the log directory exists before SCM-side state changes.
    if let Some(parent) = plan.stdout_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating log directory {}", parent.display()))?;
    }

    // Create the Job Object before spawning so we can assign the child
    // immediately. KILL_ON_JOB_CLOSE means the entire descendant tree dies
    // when this `JobObject` drops at the end of `serve`.
    let job = JobObject::create_kill_on_close()?;

    // Spawn early so we have an Arc<Mutex<Child>> to share with the handler.
    let child = spawn_child(&plan)?;
    job.assign(&child)?;
    let child = Arc::new(Mutex::new(Some(child)));

    let child_for_handler = Arc::clone(&child);
    let event_handler = move |control_event| -> ServiceControlHandlerResult {
        match control_event {
            ServiceControl::Stop => {
                if let Ok(mut guard) = child_for_handler.lock() {
                    if let Some(c) = guard.as_mut() {
                        let _ = c.kill();
                    }
                }
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        }
    };

    let status_handle = service_control_handler::register(id, event_handler)
        .map_err(|e| anyhow!("service_control_handler::register: {e}"))?;

    status_handle
        .set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: ServiceState::Running,
            controls_accepted: ServiceControlAccept::STOP,
            exit_code: ServiceExitCode::Win32(0),
            checkpoint: 0,
            wait_hint: Duration::default(),
            process_id: None,
        })
        .map_err(|e| anyhow!("set Running: {e}"))?;

    // Wait until the child exits, polling every 50ms. The handler kills the
    // child on Stop, which causes try_wait to return Some on the next tick.
    let exit_code = wait_for_child_exit(&child);

    status_handle
        .set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: ServiceState::Stopped,
            controls_accepted: ServiceControlAccept::empty(),
            exit_code: ServiceExitCode::Win32(exit_code as u32),
            checkpoint: 0,
            wait_hint: Duration::default(),
            process_id: None,
        })
        .map_err(|e| anyhow!("set Stopped: {e}"))?;

    Ok(())
}

fn wait_for_child_exit(child: &Mutex<Option<Child>>) -> i32 {
    loop {
        {
            let mut guard = child.lock().unwrap();
            if let Some(c) = guard.as_mut() {
                match c.try_wait() {
                    Ok(Some(status)) => {
                        return status.code().unwrap_or(-1);
                    }
                    Ok(None) => {} // still running
                    Err(_) => return -1,
                }
            } else {
                return -1;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg_attr(test, derive(Debug))]
struct SpawnPlan {
    executable: PathBuf,
    arguments: Vec<OsString>,
    workingdirectory: Option<PathBuf>,
    env: Vec<(OsString, OsString)>,
    stdout_path: PathBuf,
    stderr_path: PathBuf,
}

impl SpawnPlan {
    fn from_yaml(id: &str, value: &serde_json::Value, index: &Index) -> Result<Self> {
        let executable = value
            .get("executable")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("`executable` is required"))?;
        let executable = PathBuf::from(executable);

        let arguments = match value.get("arguments") {
            None => Vec::new(),
            Some(serde_json::Value::String(s)) => {
                // WinSW-compat: a single space-separated string. v1 splits on
                // whitespace; quoted-arg parsing is a v2 concern.
                s.split_whitespace().map(OsString::from).collect()
            }
            Some(serde_json::Value::Array(arr)) => arr
                .iter()
                .filter_map(|v| v.as_str().map(OsString::from))
                .collect(),
            Some(_) => {
                bail!("`arguments` must be a string or an array of strings");
            }
        };

        let workingdirectory = value
            .get("workingdirectory")
            .and_then(|v| v.as_str())
            .map(PathBuf::from);

        let env = value
            .get("env")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|entry| entry.as_object())
                    .filter_map(|m| {
                        let name = m.get("name").and_then(|v| v.as_str())?;
                        let val = m.get("value").and_then(|v| v.as_str())?;
                        Some((OsString::from(name), OsString::from(val)))
                    })
                    .collect()
            })
            .unwrap_or_default();

        let log_dir = value
            .get("log")
            .and_then(|v| v.as_object())
            .and_then(|m| m.get("logpath"))
            .and_then(|v| v.as_str())
            .map(PathBuf::from)
            .unwrap_or_else(|| index.service_dir(id));

        Ok(Self {
            executable,
            arguments,
            workingdirectory,
            env,
            stdout_path: log_dir.join(format!("{id}.out.log")),
            stderr_path: log_dir.join(format!("{id}.err.log")),
        })
    }
}

fn spawn_child(plan: &SpawnPlan) -> Result<Child> {
    let stdout_file = open_append_log(&plan.stdout_path)?;
    let stderr_file = open_append_log(&plan.stderr_path)?;

    let mut cmd = std::process::Command::new(&plan.executable);
    cmd.args(&plan.arguments);
    if let Some(cwd) = &plan.workingdirectory {
        cmd.current_dir(cwd);
    }
    for (k, v) in &plan.env {
        cmd.env(k, v);
    }
    cmd.stdout(stdout_file);
    cmd.stderr(stderr_file);

    cmd.spawn()
        .with_context(|| format!("spawning {}", plan.executable.display()))
}

fn open_append_log(path: &Path) -> Result<std::fs::File> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating log directory {}", parent.display()))?;
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))
}

/// Hand control to the SCM dispatcher. Blocks the current thread until the
/// service stops. Called from `wsm run <id>`.
pub fn dispatch(id: String) -> Result<()> {
    let _ = SERVICE_ID.set(id.clone());
    service_dispatcher::start(id, ffi_service_main)
        .map_err(|e| anyhow!("service_dispatcher::start: {e}"))
}

#[cfg(test)]
#[path = "wrapper_tests.rs"]
mod wrapper_tests;
