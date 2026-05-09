//! Stop-signal helpers used by the wrapper to ask a wrapped child to exit
//! gracefully before falling back to `TerminateProcess`.
//!
//! Two mechanisms, applied in order:
//! - [`send_ctrl_break`]: `GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid)`.
//!   Targets the child's process group (the child is the group leader when
//!   we spawn it with `CREATE_NEW_PROCESS_GROUP`). Reaches console
//!   processes; no-op for GUI processes.
//! - [`post_wm_close_to_child_windows`]: `EnumWindows` + filter by PID +
//!   `PostMessage(WM_CLOSE)`. Reaches GUI processes that handle their close
//!   button. v1 only filters by the child's own PID — descendants in the
//!   wrapper's Job Object are not yet enumerated for WM_CLOSE; the Job
//!   Object's `KILL_ON_JOB_CLOSE` cleans them up at shutdown anyway.

use std::ffi::c_void;

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
};

/// `BOOL` per Win32 — `windows-sys` aliases it to `i32` and exposes it from
/// different modules in different versions; we use `i32` directly to dodge
/// version churn.
type Bool = i32;

/// Send `CTRL_BREAK_EVENT` to `pid`'s process group. `pid` must be the
/// process group id of the target, which is the child's PID when the
/// child was spawned with `CREATE_NEW_PROCESS_GROUP`.
///
/// Returns true if the call succeeded; false otherwise. We do not surface
/// the error path because callers fall through to `WM_CLOSE` and then
/// `TerminateProcess` anyway.
pub fn send_ctrl_break(pid: u32) -> bool {
    unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid) != 0 }
}

/// Post `WM_CLOSE` to every top-level window owned by `pid`. No-op when
/// `pid` has no top-level windows (e.g., a console-only service).
pub fn post_wm_close_to_child_windows(pid: u32) {
    let mut state = EnumState { pid, count: 0 };
    let lparam = std::ptr::addr_of_mut!(state) as *mut c_void as LPARAM;
    unsafe {
        EnumWindows(Some(enum_proc), lparam);
    }
}

#[repr(C)]
struct EnumState {
    pid: u32,
    count: usize,
}

/// `EnumWindows` callback. Posts `WM_CLOSE` to `hwnd` if it is owned by the
/// PID stored in the `EnumState` passed via `lparam`.
unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> Bool {
    let state = unsafe { &mut *(lparam as *mut EnumState) };
    let mut owner_pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut owner_pid);
    }
    if owner_pid == state.pid {
        unsafe {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        state.count += 1;
    }
    1 // TRUE — continue enumeration
}

#[cfg(test)]
#[path = "stop_signal_tests.rs"]
mod stop_signal_tests;
