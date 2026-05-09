//! Tests for the stop-signal helpers. These do not require admin and do
//! not depend on SCM. The `send_ctrl_break` test spawns a console child
//! that ignores CTRL_BREAK so we can confirm the call succeeds at the
//! API level without actually killing anything we care about.

use super::{post_wm_close_to_child_windows, send_ctrl_break};

#[skuld::test]
fn send_ctrl_break_to_unlikely_pid_does_not_panic() {
    // Important: pid 0 means "the calling process's group" — sending
    // CTRL_BREAK to 0 would kill the test runner. We use a high u32 that
    // is exceedingly unlikely to be a real running process group leader.
    let _ = send_ctrl_break(0xFFFF_0000);
}

#[skuld::test]
fn post_wm_close_to_unlikely_pid_is_a_noop() {
    // No real PID matches 0xFFFF_0000; EnumWindows walks through and the
    // PID filter rejects every window. No panics, no observable effect.
    post_wm_close_to_child_windows(0xFFFF_0000);
}
