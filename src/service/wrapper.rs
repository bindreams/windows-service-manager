//! `wsm run <id>` wrapper — the body that runs when SCM invokes the
//! wsm.exe binary as a service.
//!
//! v1 stub: registers with SCM, reports `Running`, waits for `Stop`,
//! reports `Stopped`. **No wrapped child process yet.** Job Object,
//! `CREATE_NEW_PROCESS_GROUP`, retry chain, stop-signal protocol, and
//! state.json persistence all land in subsequent commits.
//!
//! Until those land a started service has nothing to do — `wsm start`
//! brings it to `Running` immediately and `wsm stop` brings it back to
//! `Stopped` cleanly. This is enough to test the CLI lifecycle plumbing
//! end-to-end.

use std::ffi::OsString;
use std::sync::OnceLock;
use std::sync::mpsc;
use std::time::Duration;

use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
    ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::{define_windows_service, service_dispatcher};

/// The id under which `wsm run <id>` was invoked. Set once by `dispatch`
/// before SCM spawns the service-main thread, read by `service_main`.
static SERVICE_ID: OnceLock<String> = OnceLock::new();

define_windows_service!(ffi_service_main, service_main);

fn service_main(_arguments: Vec<OsString>) {
    let id = match SERVICE_ID.get() {
        Some(s) => s.clone(),
        None => {
            // SERVICE_ID was never set — `dispatch` not called. This is a
            // programming error; nothing useful to do here but bail.
            return;
        }
    };
    if let Err(err) = serve(&id) {
        // SCM has a record of the failure via SetServiceStatus; we have no
        // console (we are running under SCM). Future commits will route
        // this into the Event Log; for now, drop on the floor.
        let _ = err;
    }
}

fn serve(id: &str) -> windows_service::Result<()> {
    let (shutdown_tx, shutdown_rx) = mpsc::channel::<()>();

    let event_handler = move |control_event| -> ServiceControlHandlerResult {
        match control_event {
            ServiceControl::Stop => {
                let _ = shutdown_tx.send(());
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        }
    };

    let status_handle = service_control_handler::register(id, event_handler)?;

    status_handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Running,
        controls_accepted: ServiceControlAccept::STOP,
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    })?;

    // v1 stub: nothing to do but wait for SCM to ask us to stop.
    let _ = shutdown_rx.recv();

    status_handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Stopped,
        controls_accepted: ServiceControlAccept::empty(),
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    })?;

    Ok(())
}

/// Hand control to the SCM dispatcher. Blocks the current thread until the
/// service stops. Called from `wsm run <id>`.
pub fn dispatch(id: String) -> windows_service::Result<()> {
    let _ = SERVICE_ID.set(id.clone());
    service_dispatcher::start(id, ffi_service_main)
}
