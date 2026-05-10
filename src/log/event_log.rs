//! Windows Event Log integration: a `tracing_subscriber::Layer` that
//! emits each `tracing::Event` as a `ReportEventW` call against the
//! `wsm` Event Log source, plus a one-shot `register_source` helper
//! invoked from `wsm install`.
//!
//! Event IDs match the message catalogue in `messages/messages.mc`,
//! compiled at build time and linked into `wsm.exe`. Once
//! `register_source` has set the `EventMessageFile` registry value to
//! point at `wsm.exe`, Event Viewer resolves IDs 1/2/3 to formatted
//! Information/Warning/Error entries.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use anyhow::{Context, Result, anyhow};
use windows_sys::Win32::System::EventLog::{
    DeregisterEventSource, EVENTLOG_ERROR_TYPE, EVENTLOG_INFORMATION_TYPE, EVENTLOG_WARNING_TYPE,
    RegisterEventSourceW, ReportEventW,
};
use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_WRITE};

// Event IDs MUST match the SymbolicName -> MessageId mapping in
// messages/messages.mc. Out-of-band changes will produce "description not
// found" placeholders in Event Viewer.
const WSM_EVENT_INFO: u32 = 1;
const WSM_EVENT_WARN: u32 = 2;
const WSM_EVENT_ERROR: u32 = 3;

/// Register `source_name` (typically `"wsm"`) under
/// `HKLM\SYSTEM\CurrentControlSet\Services\EventLog\Application\<source>`,
/// pointing `EventMessageFile` at `exe_path` (typically the running
/// wsm.exe). Idempotent: re-running just rewrites the values.
///
/// Requires admin (HKLM write). Called from `wsm install` once per
/// machine — the source persists across service install/uninstall cycles
/// so log entries from prior runs remain readable.
pub fn register_source(source_name: &str, exe_path: &Path) -> Result<()> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let path = format!(
        r"SYSTEM\CurrentControlSet\Services\EventLog\Application\{source_name}"
    );
    let (key, _) = hklm
        .create_subkey_with_flags(&path, KEY_WRITE)
        .with_context(|| format!("creating {path} (need admin)"))?;
    let exe_str = exe_path.to_string_lossy().to_string();
    key.set_value("EventMessageFile", &exe_str)
        .context("setting EventMessageFile")?;
    // 7 = EVENTLOG_ERROR_TYPE | EVENTLOG_WARNING_TYPE | EVENTLOG_INFORMATION_TYPE
    let types_supported: u32 = 7;
    key.set_value("TypesSupported", &types_supported)
        .context("setting TypesSupported")?;
    Ok(())
}

/// Tracing layer that mirrors level-Info-and-above events to the Windows
/// Event Log. Construction calls `RegisterEventSourceW`; `Drop` calls
/// `DeregisterEventSource`. Returns `None` if the source isn't registered
/// or the call otherwise fails.
pub struct EventLogLayer {
    handle: usize,
}

unsafe impl Send for EventLogLayer {}
unsafe impl Sync for EventLogLayer {}

impl EventLogLayer {
    pub fn new(source_name: &str) -> Option<Self> {
        let wide: Vec<u16> = OsStr::new(source_name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe { RegisterEventSourceW(std::ptr::null(), wide.as_ptr()) };
        if handle.is_null() {
            return None;
        }
        Some(Self {
            handle: handle as usize,
        })
    }

    fn report(&self, event_type: u16, event_id: u32, message: &str) {
        let wide: Vec<u16> = OsStr::new(message)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let strings: [*const u16; 1] = [wide.as_ptr()];
        unsafe {
            ReportEventW(
                self.handle as _,
                event_type,
                0, // category
                event_id,
                std::ptr::null_mut(),     // user SID
                1,                        // num strings
                0,                        // raw data size
                strings.as_ptr(),
                std::ptr::null_mut(),     // raw data
            );
        }
    }
}

impl Drop for EventLogLayer {
    fn drop(&mut self) {
        unsafe {
            DeregisterEventSource(self.handle as _);
        }
    }
}

impl<S> tracing_subscriber::Layer<S> for EventLogLayer
where
    S: tracing::Subscriber,
{
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let level = *event.metadata().level();
        let (event_type, event_id) = match level {
            tracing::Level::ERROR => (EVENTLOG_ERROR_TYPE, WSM_EVENT_ERROR),
            tracing::Level::WARN => (EVENTLOG_WARNING_TYPE, WSM_EVENT_WARN),
            tracing::Level::INFO => (EVENTLOG_INFORMATION_TYPE, WSM_EVENT_INFO),
            // DEBUG and TRACE go only to the file layer — Event Log is for
            // ops-grade signals.
            _ => return,
        };

        let mut visitor = MessageVisitor {
            message: String::new(),
            extras: Vec::new(),
        };
        event.record(&mut visitor);
        let formatted = if visitor.extras.is_empty() {
            visitor.message
        } else {
            format!("{} ({})", visitor.message, visitor.extras.join(", "))
        };

        self.report(event_type, event_id, &formatted);
    }
}

/// Capture the `message` field plus a flat key=value list of any other
/// fields on the event, formatted for ReportEventW's `%1` substitution.
struct MessageVisitor {
    message: String,
    extras: Vec<String>,
}

impl tracing::field::Visit for MessageVisitor {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_string();
        } else {
            self.extras.push(format!("{}={}", field.name(), value));
        }
    }
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        } else {
            self.extras.push(format!("{}={:?}", field.name(), value));
        }
    }
    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.extras.push(format!("{}={value}", field.name()));
    }
    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.extras.push(format!("{}={value}", field.name()));
    }
    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        self.extras.push(format!("{}={value}", field.name()));
    }
}

/// Lookup helper for the install command: yes/no, is `wsm` already
/// registered? Read-only — works without admin.
pub fn source_registered(source_name: &str) -> bool {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let path = format!(
        r"SYSTEM\CurrentControlSet\Services\EventLog\Application\{source_name}"
    );
    hklm.open_subkey(&path).is_ok()
}

#[allow(dead_code)] // exposed for parity with `register_source`; used by tests / future uninstall
pub fn deregister_source(source_name: &str) -> Result<()> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let path = format!(r"SYSTEM\CurrentControlSet\Services\EventLog\Application\{source_name}");
    hklm.delete_subkey(&path)
        .map_err(|e| anyhow!("deleting {path}: {e}"))
}
