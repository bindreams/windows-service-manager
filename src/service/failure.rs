//! Wrapper-level on-failure chain. The YAML's `onfailure:` array drives a
//! per-service retry sequence: when the wrapped child exits non-zero, the
//! wrapper consults `onfailure[i]` for what to do next, increments `i`,
//! and after a `resetfailure` window of stable running resets `i` to 0.
//!
//! v1 supports the `restart`, `none`, and `reboot` action types. The
//! supported >3 actions design (decision #15 in the plan) is delivered
//! here at the wrapper level — SCM's failure-action quirks (the catalogue
//! is effectively capped at three) do not apply because we manage the
//! retry sequence ourselves.

use std::time::Duration;

use serde_json::Value;

use crate::service::wrapper::parse_winsw_timespan;

/// One step in the on-failure chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnFailureAction {
    /// Spawn the wrapped child again after `delay`.
    Restart { delay: Duration },
    /// Terminate the wrapper. SCM will see the service stop with the
    /// child's last exit code.
    None,
    /// Reboot Windows after `delay`. Terminal.
    Reboot { delay: Duration },
}

/// Parse the `onfailure:` array from the YAML root.
pub fn parse_onfailure(value: &Value) -> Vec<OnFailureAction> {
    let Some(arr) = value.get("onfailure").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|entry| {
            let obj = entry.as_object()?;
            let action = obj.get("action").and_then(|v| v.as_str())?;
            let delay = obj
                .get("delay")
                .and_then(|v| v.as_str())
                .and_then(parse_winsw_timespan)
                .unwrap_or(Duration::ZERO);
            match action {
                "restart" => Some(OnFailureAction::Restart { delay }),
                "none" => Some(OnFailureAction::None),
                "reboot" => Some(OnFailureAction::Reboot { delay }),
                _ => None, // schema validates the enum, but tolerate unknowns
            }
        })
        .collect()
}

/// `resetfailure: "1 hour"` → `Duration`. After the wrapped child has run
/// stably for this long, the on-failure index resets to 0.
pub fn parse_resetfailure(value: &Value) -> Option<Duration> {
    value
        .get("resetfailure")
        .and_then(|v| v.as_str())
        .and_then(parse_winsw_timespan)
}

#[cfg(test)]
#[path = "failure_tests.rs"]
mod failure_tests;
