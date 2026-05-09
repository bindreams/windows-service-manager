//! Runtime JSON Schema validation. Used by `wsm validate` and at load time
//! by every command that reads a YAML config.

use std::fmt::Write as _;
use std::sync::OnceLock;

use anyhow::{Result, anyhow};
use serde_json::Value;

const SCHEMA_BYTES: &[u8] = include_bytes!("../../schema/wsm-service.schema.json");

fn schema() -> &'static Value {
    static SCHEMA: OnceLock<Value> = OnceLock::new();
    SCHEMA.get_or_init(|| {
        serde_json::from_slice(SCHEMA_BYTES).expect("embedded schema is invalid JSON")
    })
}

fn compiled_validator() -> &'static jsonschema::Validator {
    static VALIDATOR: OnceLock<jsonschema::Validator> = OnceLock::new();
    VALIDATOR.get_or_init(|| {
        jsonschema::draft7::new(schema()).expect("embedded schema fails to compile as draft-07")
    })
}

/// Validate a YAML document against the embedded schema. On failure, returns
/// an error whose `Display` lists every validation error with its JSON pointer.
/// Error ordering is whatever `jsonschema` produces and is not guaranteed
/// stable across versions.
pub fn validate_yaml(yaml_text: &str) -> Result<()> {
    let value: Value =
        serde_yaml_ng::from_str(yaml_text).map_err(|e| anyhow!("YAML parse error: {e}"))?;

    let v = compiled_validator();
    let errors: Vec<_> = v.iter_errors(&value).collect();
    if errors.is_empty() {
        return Ok(());
    }

    let mut msg = String::from("schema validation failed:\n");
    for err in errors {
        writeln!(msg, "  - {err} (at {})", err.instance_path).unwrap();
    }
    msg.truncate(msg.trim_end().len());
    Err(anyhow!(msg))
}

#[cfg(test)]
#[path = "validator_tests.rs"]
mod validator_tests;
