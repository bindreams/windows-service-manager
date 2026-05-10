//! Thin wrappers over the `windows-service` crate, exposing the subset of
//! Service Control Manager (SCM) operations wsm needs.
//!
//! All mutations require the calling process to be running with admin
//! privileges; reads (`service_exists`, `query_state`) work for ordinary
//! users.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use windows_service::service::{
    ServiceAccess, ServiceAction, ServiceActionType, ServiceDependency, ServiceErrorControl,
    ServiceFailureActions, ServiceFailureResetPeriod, ServiceInfo, ServiceStartType, ServiceState,
    ServiceType,
};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};

/// Open the local Service Control Manager.
///
/// Set `mutating = true` when you intend to call `create_service` or otherwise
/// mutate the SCM database; that requires `CREATE_SERVICE` rights, which in
/// turn require the process to be elevated. `mutating = false` only requests
/// `CONNECT` and works for ordinary users — useful for queries.
pub fn open(mutating: bool) -> Result<ServiceManager> {
    let access = if mutating {
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE
    } else {
        ServiceManagerAccess::CONNECT
    };
    ServiceManager::local_computer(None::<&str>, access).context("opening Service Control Manager")
}

/// Parameters for creating a wsm-managed service in SCM.
///
/// `binary_path` is the absolute path to `wsm.exe`. `launch_args` are the
/// arguments SCM passes to that exe at start time — for wsm-managed services
/// this is `["run", id]`.
pub struct CreateParams<'a> {
    pub id: &'a str,
    pub display_name: &'a str,
    pub description: Option<&'a str>,
    pub start_type: ServiceStartType,
    pub delayed_auto_start: bool,
    pub depend: Vec<&'a str>,
    pub account_name: Option<&'a str>,
    pub account_password: Option<&'a str>,
    pub binary_path: PathBuf,
    pub launch_args: Vec<&'a str>,
}

/// Create a service. The returned `Service` handle is dropped immediately;
/// the service remains registered with SCM.
pub fn create_service(scm: &ServiceManager, params: &CreateParams<'_>) -> Result<()> {
    let info = ServiceInfo {
        name: OsString::from(params.id),
        display_name: OsString::from(params.display_name),
        service_type: ServiceType::OWN_PROCESS,
        start_type: params.start_type,
        error_control: ServiceErrorControl::Normal,
        executable_path: params.binary_path.clone(),
        launch_arguments: params
            .launch_args
            .iter()
            .map(|a| OsString::from(*a))
            .collect(),
        dependencies: params
            .depend
            .iter()
            .map(|d| ServiceDependency::Service(OsString::from(*d)))
            .collect(),
        account_name: params.account_name.map(OsString::from),
        account_password: params.account_password.map(OsString::from),
    };
    let service = scm
        .create_service(&info, ServiceAccess::CHANGE_CONFIG)
        .with_context(|| format!("CreateService for {:?}", params.id))?;

    if let Some(desc) = params.description {
        service
            .set_description(desc)
            .with_context(|| format!("set_description for {:?}", params.id))?;
    }
    if params.delayed_auto_start && params.start_type == ServiceStartType::AutoStart {
        service
            .set_delayed_auto_start(true)
            .with_context(|| format!("set_delayed_auto_start for {:?}", params.id))?;
    }
    apply_default_failure_actions_best_effort(&service, params.id);
    Ok(())
}

/// Default SCM-level failure actions for wsm-managed services. These fire
/// only if `wsm.exe` *itself* crashes — wrapped-child crashes are handled
/// by the wrapper-level `onfailure` chain. Two restart attempts (1 min
/// apart), then "none" so an operator notices a persistent wrapper bug.
fn default_wrapper_failure_actions() -> ServiceFailureActions {
    ServiceFailureActions {
        // 24 h: after this much stable runtime, the failure index resets.
        reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(86400)),
        reboot_msg: None,
        command: None,
        actions: Some(vec![
            ServiceAction {
                action_type: ServiceActionType::Restart,
                delay: Duration::from_secs(60),
            },
            ServiceAction {
                action_type: ServiceActionType::Restart,
                delay: Duration::from_secs(60),
            },
            ServiceAction {
                action_type: ServiceActionType::None,
                delay: Duration::default(),
            },
        ]),
    }
}

/// Update an existing service's SCM-level configuration. Replaces all fields
/// covered by `ChangeServiceConfigW` plus description and delayed-auto-start.
/// Account password is only sent if `params.account_password` is `Some`;
/// per Win32, passing NULL leaves the existing password alone.
pub fn update_service(scm: &ServiceManager, params: &CreateParams<'_>) -> Result<()> {
    let info = ServiceInfo {
        name: OsString::from(params.id),
        display_name: OsString::from(params.display_name),
        service_type: ServiceType::OWN_PROCESS,
        start_type: params.start_type,
        error_control: ServiceErrorControl::Normal,
        executable_path: params.binary_path.clone(),
        launch_arguments: params
            .launch_args
            .iter()
            .map(|a| OsString::from(*a))
            .collect(),
        dependencies: params
            .depend
            .iter()
            .map(|d| ServiceDependency::Service(OsString::from(*d)))
            .collect(),
        account_name: params.account_name.map(OsString::from),
        account_password: params.account_password.map(OsString::from),
    };
    let service = scm
        .open_service(params.id, ServiceAccess::CHANGE_CONFIG)
        .with_context(|| format!("OpenService(CHANGE_CONFIG) for {:?}", params.id))?;
    service
        .change_config(&info)
        .with_context(|| format!("ChangeServiceConfig for {:?}", params.id))?;
    if let Some(desc) = params.description {
        service
            .set_description(desc)
            .with_context(|| format!("set_description for {:?}", params.id))?;
    }
    let want_delayed =
        params.delayed_auto_start && params.start_type == ServiceStartType::AutoStart;
    service
        .set_delayed_auto_start(want_delayed)
        .with_context(|| format!("set_delayed_auto_start for {:?}", params.id))?;
    apply_default_failure_actions_best_effort(&service, params.id);
    Ok(())
}

/// Apply [`default_wrapper_failure_actions`] to `service`, swallowing failures
/// with a stderr warning. `ChangeServiceConfig2(SERVICE_CONFIG_FAILURE_ACTIONS)`
/// can return `ERROR_ACCESS_DENIED` even when the caller has
/// `SERVICE_CHANGE_CONFIG` if the process token lacks `SeShutdownPrivilege` —
/// notably, admin tokens in non-interactive sessions on Windows Server
/// (including GitHub Actions `runneradmin`) often do. This is non-fatal:
/// SCM-level failure actions only fire if `wsm.exe` itself crashes, and the
/// wrapper-level on-failure chain handles wrapped-child crashes regardless.
fn apply_default_failure_actions_best_effort(
    service: &windows_service::service::Service,
    id: &str,
) {
    if let Err(err) = service.update_failure_actions(default_wrapper_failure_actions()) {
        eprintln!(
            "warning: could not set default SCM failure actions for {id:?} ({err}); \
             a wsm.exe wrapper crash will leave the service Stopped instead of \
             auto-recovering. Wrapped-child crashes are unaffected."
        );
    }
}

/// Mark the service for deletion. The service is removed once all open
/// handles to it close and any running instance has stopped.
pub fn delete_service(scm: &ServiceManager, id: &str) -> Result<()> {
    let service = scm
        .open_service(id, ServiceAccess::DELETE)
        .with_context(|| format!("OpenService(DELETE) for {id:?}"))?;
    service
        .delete()
        .with_context(|| format!("DeleteService {id:?}"))?;
    Ok(())
}

/// Lightweight check: does a service with this name exist in SCM?
pub fn service_exists(scm: &ServiceManager, id: &str) -> bool {
    scm.open_service(id, ServiceAccess::QUERY_STATUS).is_ok()
}

/// Subset of `ServiceConfig` shaped for direct comparison against
/// `ScmFields`. Notably missing:
/// - `description` and `delayed_auto_start`: the `windows-service` crate
///   exposes setters for these but no getters in v1; drift on those fields
///   is not detected.
/// - `launch_command`: SCM stores the binary path and launch arguments
///   joined into a single escaped command line, not separately. We do not
///   diff this — it is always `<wsm.exe> run <id>` and changes only if the
///   wsm install location moves.
#[derive(Debug, Clone)]
pub struct LiveConfig {
    pub display_name: String,
    pub start_type: ServiceStartType,
    pub depend: Vec<String>,
    pub account_name: String,
}

/// Read back the current SCM configuration for diffing against the YAML.
/// Requires only `QUERY_CONFIG`, which is available to non-admins.
pub fn query_full_config(scm: &ServiceManager, id: &str) -> Result<LiveConfig> {
    let service = scm
        .open_service(id, ServiceAccess::QUERY_CONFIG)
        .with_context(|| format!("OpenService(QUERY_CONFIG) for {id:?}"))?;
    let cfg = service
        .query_config()
        .with_context(|| format!("QueryServiceConfig {id:?}"))?;

    let depend = cfg
        .dependencies
        .iter()
        .map(|d| match d {
            ServiceDependency::Service(s) => s.to_string_lossy().into_owned(),
            ServiceDependency::Group(s) => format!("+{}", s.to_string_lossy()),
        })
        .collect();

    Ok(LiveConfig {
        display_name: cfg.display_name.to_string_lossy().into_owned(),
        start_type: cfg.start_type,
        depend,
        account_name: cfg
            .account_name
            .as_deref()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
    })
}

/// Current running state per `QueryServiceStatus`.
pub fn query_state(scm: &ServiceManager, id: &str) -> Result<ServiceState> {
    let service = scm
        .open_service(id, ServiceAccess::QUERY_STATUS)
        .with_context(|| format!("OpenService(QUERY_STATUS) for {id:?}"))?;
    let status = service
        .query_status()
        .with_context(|| format!("QueryServiceStatus {id:?}"))?;
    Ok(status.current_state)
}

/// Request the service to start. Returns immediately after SCM accepts the
/// request; the service may still be in `StartPending` state. Use
/// `wait_for_state` to block until it transitions.
pub fn start_service(scm: &ServiceManager, id: &str) -> Result<()> {
    let service = scm
        .open_service(id, ServiceAccess::START)
        .with_context(|| format!("OpenService(START) for {id:?}"))?;
    service
        .start::<&std::ffi::OsStr>(&[])
        .with_context(|| format!("StartService {id:?}"))?;
    Ok(())
}

/// Send `SERVICE_CONTROL_STOP`. Returns the post-control status.
pub fn stop_service(scm: &ServiceManager, id: &str) -> Result<ServiceState> {
    let service = scm
        .open_service(id, ServiceAccess::STOP)
        .with_context(|| format!("OpenService(STOP) for {id:?}"))?;
    let status = service
        .stop()
        .with_context(|| format!("ControlService(STOP) {id:?}"))?;
    Ok(status.current_state)
}

/// Poll `query_state` until it reaches `target` or `timeout` elapses.
/// Polls at ~50ms intervals.
pub fn wait_for_state(
    scm: &ServiceManager,
    id: &str,
    target: ServiceState,
    timeout: Duration,
) -> Result<()> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let state = query_state(scm, id)?;
        if state == target {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            anyhow::bail!(
                "timeout waiting for {id:?} to reach {target:?}; last observed {state:?}"
            );
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
