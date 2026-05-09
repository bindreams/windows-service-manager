//! Skuld precondition: SCM-mutating tests must run as an elevated user.

/// Returns `Ok(())` if the current process is elevated, `Err(reason)` if not.
/// Skuld surfaces the latter as `ignored: <reason>` in the test summary —
/// tests are not silently skipped (per CLAUDE.md), they appear with their
/// reason in the unavailability section.
pub fn admin_required() -> Result<(), String> {
    if is_elevated::is_elevated() {
        Ok(())
    } else {
        Err("test requires admin (run from elevated PowerShell or `Start-Process powershell -Verb RunAs`)".to_string())
    }
}
