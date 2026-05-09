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

/// Parse a YAML document into a JSON `Value`. Wraps `serde_yaml_ng` errors
/// in a uniform "YAML parse error" anyhow context.
pub fn parse_yaml(yaml_text: &str) -> Result<Value> {
    serde_yaml_ng::from_str(yaml_text).map_err(|e| anyhow!("YAML parse error: {e}"))
}

/// Validate a JSON `Value` against the embedded schema. On failure, returns
/// an error whose `Display` lists every validation error with its JSON pointer.
/// Error ordering is whatever `jsonschema` produces and is not guaranteed
/// stable across versions.
pub fn validate_value(value: &Value) -> Result<()> {
    let v = compiled_validator();
    let errors: Vec<_> = v.iter_errors(value).collect();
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

/// Convenience wrapper: parse `yaml_text` and validate the parsed value.
pub fn validate_yaml(yaml_text: &str) -> Result<()> {
    let value = parse_yaml(yaml_text)?;
    validate_value(&value)
}

/// A non-fatal advisory: a field present in the YAML is parsed but not yet
/// executed by the wrapper. Per the v1 strategy "parse-everything, implement-most",
/// these surface as warnings, not errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    /// JSON pointer of the offending field, e.g. `/priority` or `/log/sizeThreshold`.
    pub path: String,
    /// Human-readable explanation.
    pub message: String,
}

/// Walk a parsed YAML value against the schema looking for fields annotated
/// with `x-wsm-implemented: false`. Each occurrence becomes one `Warning`.
/// Sub-fields of an unimplemented field are not walked further (one warning
/// per unimplemented subtree).
pub fn collect_warnings(value: &Value) -> Vec<Warning> {
    let mut warnings = Vec::new();
    let mut path = Vec::<String>::new();
    walk_for_warnings(value, schema(), &mut path, &mut warnings);
    warnings
}

fn walk_for_warnings(
    instance: &Value,
    schema_node: &Value,
    path: &mut Vec<String>,
    warnings: &mut Vec<Warning>,
) {
    let Some(instance_obj) = instance.as_object() else {
        return;
    };
    let Some(schema_props) = schema_node.get("properties").and_then(Value::as_object) else {
        return;
    };

    for (key, sub_value) in instance_obj {
        let Some(sub_schema) = schema_props.get(key) else {
            continue;
        };
        if sub_schema.get("x-wsm-implemented") == Some(&Value::Bool(false)) {
            path.push(key.clone());
            warnings.push(Warning {
                path: format!("/{}", path.join("/")),
                message: "field is parsed but not implemented in v1; it has no runtime effect"
                    .to_string(),
            });
            path.pop();
            continue;
        }
        path.push(key.clone());
        walk_for_warnings(sub_value, sub_schema, path, warnings);
        path.pop();
    }
}

#[cfg(test)]
#[path = "validator_tests.rs"]
mod validator_tests;
