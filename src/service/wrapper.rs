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
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
    ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::{define_windows_service, service_dispatcher};
use windows_sys::Win32::System::Console::AllocConsole;
use windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP;

use crate::config::validator;
use crate::index::Index;
use crate::log as wsm_log;
use crate::service::failure::{OnFailureAction, parse_onfailure, parse_resetfailure};
use crate::service::job_object::JobObject;
use crate::service::stop_signal;

const DEFAULT_STOP_TIMEOUT: Duration = Duration::from_secs(15);
const DEFAULT_RESET_FAILURE: Duration = Duration::from_secs(3600); // 1 hour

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

    // Tracing initialization first — log everything we do from here on into
    // <id>/wsm.log. The guard must outlive the wrapper run.
    let _log_guard = wsm_log::init_wrapper_log(&index.service_dir(id).join("wsm.log")).ok();
    tracing::info!(service = %id, "wsm wrapper starting");

    let yaml_text = index
        .read_config(id)
        .with_context(|| format!("loading config for service {id:?}"))?;
    let value = validator::parse_yaml(&yaml_text)?;
    validator::validate_value(&value)?;

    let plan = SpawnPlan::from_yaml(id, &value, &index)?;
    let stop_timeout = parse_stop_timeout(&value).unwrap_or(DEFAULT_STOP_TIMEOUT);
    let onfailure = parse_onfailure(&value);
    let resetfailure = parse_resetfailure(&value).unwrap_or(DEFAULT_RESET_FAILURE);

    // Make sure the log directory exists before SCM-side state changes.
    if let Some(parent) = plan.stdout_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating log directory {}", parent.display()))?;
    }

    // Allocate a console for the wrapper so `GenerateConsoleCtrlEvent` has
    // somewhere to send the CTRL_BREAK_EVENT. Services run without a
    // console by default; ignore errors (`AllocConsole` returns 0 if one
    // already exists, which is fine).
    unsafe {
        AllocConsole();
    }

    // Create the Job Object up front. We assign each spawned child to it,
    // and KILL_ON_JOB_CLOSE means the entire descendant tree dies when
    // `serve` returns.
    let job = JobObject::create_kill_on_close()?;

    // Stop request flag set from the SCM control handler. The handler must
    // return quickly (~30 s SCM timeout); the actual graceful-stop
    // sequence runs from the main wait loop instead, so we just set a flag
    // here and let the loop pick it up.
    let stop_requested = Arc::new(AtomicBool::new(false));
    let stop_for_handler = Arc::clone(&stop_requested);
    let event_handler = move |control_event| -> ServiceControlHandlerResult {
        match control_event {
            ServiceControl::Stop => {
                stop_for_handler.store(true, Ordering::SeqCst);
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

    let exit_code = run_with_retries(
        &plan,
        &job,
        &onfailure,
        resetfailure,
        &stop_requested,
        stop_timeout,
        &index,
        id,
    )?;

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

fn run_with_retries(
    plan: &SpawnPlan,
    job: &JobObject,
    onfailure: &[OnFailureAction],
    resetfailure: Duration,
    stop_requested: &AtomicBool,
    stop_timeout: Duration,
    index: &Index,
    id: &str,
) -> Result<i32> {
    #![allow(unused_assignments)]

    // Resume retry_index from disk so an SCM-initiated wrapper restart
    // (e.g., after a wsm.exe crash and SCM-level recovery) does not start
    // the chain over from action 0. spawn_count is informational.
    let mut state = index.read_state(id).unwrap_or_default();
    let mut last_exit_code = 0i32;

    loop {
        let child = spawn_child(plan)?;
        let pid = child.id();
        job.assign(&child)?;
        state.child_pid = Some(pid);
        state.spawn_count = state.spawn_count.saturating_add(1);
        let _ = index.write_state(id, &state);
        tracing::info!(
            service = %id,
            pid,
            spawn = state.spawn_count,
            "child spawned"
        );

        let child = Arc::new(Mutex::new(Some(child)));
        let spawn_at = Instant::now();
        last_exit_code = run_one_child(&child, stop_requested, stop_timeout);

        // Clear the recorded PID now that the child is gone.
        state.child_pid = None;
        tracing::info!(
            service = %id,
            pid,
            exit_code = last_exit_code,
            "child exited"
        );

        if stop_requested.load(Ordering::SeqCst) {
            let _ = index.write_state(id, &state);
            tracing::info!(service = %id, "stop requested; wrapper exiting");
            break;
        }
        if last_exit_code == 0 {
            let _ = index.write_state(id, &state);
            tracing::info!(service = %id, "child exited cleanly; wrapper exiting");
            break;
        }

        if spawn_at.elapsed() >= resetfailure {
            tracing::info!(
                service = %id,
                "child ran stably for >= resetfailure; resetting on-failure index to 0"
            );
            state.retry_index = 0;
        }

        let action = match onfailure.get(state.retry_index) {
            Some(a) => a.clone(),
            None => {
                let _ = index.write_state(id, &state);
                tracing::warn!(
                    service = %id,
                    retry_index = state.retry_index,
                    "on-failure chain exhausted; wrapper giving up"
                );
                break;
            }
        };

        let delay = match action {
            OnFailureAction::Restart { delay } => {
                tracing::info!(
                    service = %id,
                    retry_index = state.retry_index,
                    delay_ms = delay.as_millis() as u64,
                    "on-failure: restart"
                );
                delay
            }
            OnFailureAction::None => {
                let _ = index.write_state(id, &state);
                tracing::info!(
                    service = %id,
                    retry_index = state.retry_index,
                    "on-failure: none (terminal); wrapper exiting"
                );
                break;
            }
            OnFailureAction::Reboot { delay } => {
                tracing::warn!(
                    service = %id,
                    retry_index = state.retry_index,
                    delay_ms = delay.as_millis() as u64,
                    "on-failure: reboot (terminal)"
                );
                if !sleep_interruptible(delay, stop_requested) {
                    let _ = index.write_state(id, &state);
                    break;
                }
                let _ = trigger_reboot();
                let _ = index.write_state(id, &state);
                break;
            }
        };

        if !sleep_interruptible(delay, stop_requested) {
            let _ = index.write_state(id, &state);
            tracing::info!(service = %id, "stop requested during retry delay");
            break;
        }
        state.retry_index = state.retry_index.saturating_add(1);
        let _ = index.write_state(id, &state);
    }

    tracing::info!(service = %id, "wrapper exiting");
    Ok(last_exit_code)
}

/// Sleep for `total`, polling `stop_requested` every 50 ms. Returns `false`
/// if the sleep was interrupted by a stop request, `true` if it ran to
/// completion.
fn sleep_interruptible(total: Duration, stop_requested: &AtomicBool) -> bool {
    let deadline = Instant::now() + total;
    while Instant::now() < deadline {
        if stop_requested.load(Ordering::SeqCst) {
            return false;
        }
        let chunk = std::cmp::min(deadline - Instant::now(), Duration::from_millis(50));
        std::thread::sleep(chunk);
    }
    true
}

/// Best-effort Windows reboot via `ExitWindowsEx`. Requires
/// `SeShutdownPrivilege`; v1 services run as LocalSystem which has it by
/// default. Returns `Ok` even if the call fails (the reboot action is
/// terminal regardless — the wrapper is about to exit).
fn trigger_reboot() -> Result<()> {
    // Implementation deferred — adding ExitWindowsEx requires more
    // windows-sys features and a token-privilege-adjustment dance. v1 logs
    // the request and exits; the user can manually reboot. A real reboot
    // implementation lands when the Event Log integration is in place
    // (we'd want to record the reboot trigger).
    eprintln!("on-failure: reboot requested (not implemented in v1; wrapper exiting)");
    Ok(())
}

fn run_one_child(
    child: &Mutex<Option<Child>>,
    stop_requested: &AtomicBool,
    stop_timeout: Duration,
) -> i32 {
    let mut stop_phase: Option<StopPhase> = None;
    let stop_started_at = std::cell::Cell::new(None::<Instant>);

    loop {
        // Reap the child if it has exited.
        {
            let mut guard = child.lock().unwrap();
            match guard.as_mut().and_then(|c| c.try_wait().ok().flatten()) {
                Some(status) => return status.code().unwrap_or(-1),
                None => {} // still running, or no child (shouldn't happen)
            }
            if guard.is_none() {
                return -1;
            }
        }

        // Drive the stop sequence if SCM asked.
        if stop_requested.load(Ordering::SeqCst) {
            let pid = {
                let guard = child.lock().unwrap();
                guard.as_ref().map(|c| c.id())
            };
            if let Some(pid) = pid {
                stop_phase = advance_stop(stop_phase, pid, &stop_started_at, stop_timeout, child);
                if matches!(stop_phase, Some(StopPhase::Killed)) {
                    // try_wait will pick it up on the next tick.
                }
            }
        }

        std::thread::sleep(Duration::from_millis(50));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopPhase {
    SentCtrlBreak,
    SentWmClose,
    Killed,
}

fn advance_stop(
    current: Option<StopPhase>,
    pid: u32,
    stop_started_at: &std::cell::Cell<Option<Instant>>,
    stop_timeout: Duration,
    child: &Mutex<Option<Child>>,
) -> Option<StopPhase> {
    // Each phase gets up to half the timeout; if it elapses without the
    // child exiting, escalate to the next phase. Total worst case is
    // stop_timeout (CTRL_BREAK + WM_CLOSE) before the TerminateProcess
    // fallback kicks in.
    let phase_budget = stop_timeout / 2;

    match current {
        None => {
            stop_signal::send_ctrl_break(pid);
            stop_started_at.set(Some(Instant::now()));
            Some(StopPhase::SentCtrlBreak)
        }
        Some(StopPhase::SentCtrlBreak) => {
            if elapsed_since(stop_started_at) >= phase_budget {
                stop_signal::post_wm_close_to_child_windows(pid);
                stop_started_at.set(Some(Instant::now()));
                Some(StopPhase::SentWmClose)
            } else {
                current
            }
        }
        Some(StopPhase::SentWmClose) => {
            if elapsed_since(stop_started_at) >= phase_budget {
                if let Ok(mut guard) = child.lock() {
                    if let Some(c) = guard.as_mut() {
                        let _ = c.kill();
                    }
                }
                Some(StopPhase::Killed)
            } else {
                current
            }
        }
        Some(StopPhase::Killed) => current,
    }
}

fn elapsed_since(started_at: &std::cell::Cell<Option<Instant>>) -> Duration {
    started_at
        .get()
        .map(|t| t.elapsed())
        .unwrap_or(Duration::ZERO)
}

/// Parse `stoptimeout: "15 sec"` from the YAML. Accepts WinSW's loose
/// format. Returns `None` if the field is absent or malformed; the caller
/// falls back to [`DEFAULT_STOP_TIMEOUT`].
fn parse_stop_timeout(value: &serde_json::Value) -> Option<Duration> {
    let raw = value.get("stoptimeout")?.as_str()?;
    parse_winsw_timespan(raw)
}

pub fn parse_winsw_timespan(s: &str) -> Option<Duration> {
    let s = s.trim();
    let (num, unit) = s.split_once(|c: char| c.is_whitespace())?;
    let n: u64 = num.trim().parse().ok()?;
    let unit = unit.trim().to_lowercase();
    let secs = match unit.as_str() {
        "ms" | "msec" | "msecs" | "millis" | "millisecond" | "milliseconds" => {
            return Some(Duration::from_millis(n));
        }
        "s" | "sec" | "secs" | "second" | "seconds" => n,
        "min" | "mins" | "minute" | "minutes" => n.saturating_mul(60),
        "h" | "hr" | "hrs" | "hour" | "hours" => n.saturating_mul(3600),
        "day" | "days" => n.saturating_mul(86400),
        _ => return None,
    };
    Some(Duration::from_secs(secs))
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
    // CREATE_NEW_PROCESS_GROUP makes the child the leader of its own process
    // group (group id == child pid). That is what `GenerateConsoleCtrlEvent`
    // targets when we send `CTRL_BREAK_EVENT` for graceful shutdown.
    cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);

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
