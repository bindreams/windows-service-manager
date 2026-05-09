//! `<id|path>` subject resolution shared by every CLI command that operates
//! on an installed service: if the argument is an existing file path, read
//! its YAML and extract the `id`; otherwise treat it verbatim as the id.

use std::path::Path;

use anyhow::{Context, Result, anyhow};

use crate::config::validator;

pub fn resolve(subject: &str) -> Result<String> {
    let path = Path::new(subject);
    if path.is_file() {
        let yaml = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        let value = validator::parse_yaml(&yaml)?;
        let id = value
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                anyhow!(
                    "YAML at {} is missing the required `id` field",
                    path.display()
                )
            })?;
        Ok(id.to_string())
    } else {
        Ok(subject.to_string())
    }
}
