//! Shared helper to extract SCM-relevant fields from a parsed service YAML
//! `serde_json::Value` into an owned struct. Both `wsm install` and
//! `wsm apply` need this; centralizing it keeps them in lockstep.

use std::path::PathBuf;

use anyhow::{Context, Result};
use windows_service::service::ServiceStartType;

use crate::service::scm;

/// Owned form of `scm::CreateParams`. Lifetimes are easier when the strings
/// live on the heap. Convert with [`as_create_params`] before calling SCM.
pub struct ScmFields {
    pub id: String,
    pub display_name: String,
    pub description: Option<String>,
    pub start_type: ServiceStartType,
    pub delayed_auto_start: bool,
    pub depend: Vec<String>,
    pub account_name: Option<String>,
    pub account_password: Option<String>,
    pub binary_path: PathBuf,
    pub launch_args: Vec<String>,
}

impl ScmFields {
    pub fn from_yaml(id: &str, value: &serde_json::Value) -> Result<Self> {
        let display_name = value
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(id)
            .to_string();
        let description = value
            .get("description")
            .and_then(|v| v.as_str())
            .map(str::to_string);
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
        let depend: Vec<String> = value
            .get("depend")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|d| d.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let account_name = value
            .get("serviceaccount")
            .and_then(|v| v.as_object())
            .and_then(|m| m.get("username"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let account_password = if account_name.is_some() {
            std::env::var("WSM_SERVICE_PASSWORD").ok()
        } else {
            None
        };
        let binary_path = std::env::current_exe().context("resolving wsm.exe path")?;
        let launch_args = vec!["run".to_string(), id.to_string()];

        Ok(Self {
            id: id.to_string(),
            display_name,
            description,
            start_type,
            delayed_auto_start,
            depend,
            account_name,
            account_password,
            binary_path,
            launch_args,
        })
    }

    pub fn as_create_params(&self) -> scm::CreateParams<'_> {
        scm::CreateParams {
            id: &self.id,
            display_name: &self.display_name,
            description: self.description.as_deref(),
            start_type: self.start_type,
            delayed_auto_start: self.delayed_auto_start,
            depend: self.depend.iter().map(String::as_str).collect(),
            account_name: self.account_name.as_deref(),
            account_password: self.account_password.as_deref(),
            binary_path: self.binary_path.clone(),
            launch_args: self.launch_args.iter().map(String::as_str).collect(),
        }
    }
}
