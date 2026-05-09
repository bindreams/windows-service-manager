use super::{compiled_validator, validate_yaml};

// Schema-compile canary =====
// If this test fails, the embedded schema regressed.

#[test]
fn embedded_schema_compiles_as_draft7() {
    let _ = compiled_validator();
}

// Happy path =====

#[test]
fn accepts_minimal_valid_yaml() {
    let yaml = "id: my-service\n";
    validate_yaml(yaml).expect("should accept a YAML with a valid id");
}

// Required-field rejections =====

#[test]
fn rejects_missing_id() {
    let yaml = "name: My Service\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("id") || err.contains("required"),
        "error should mention missing id, got: {err}"
    );
}

// `id` pattern boundaries =====

#[test]
fn accepts_id_at_min_length_one() {
    validate_yaml("id: a\n").expect("single-char id should be accepted");
}

#[test]
fn accepts_id_at_max_length_eighty() {
    let id = "a".repeat(80);
    validate_yaml(&format!("id: {id}\n")).expect("80-char id should be accepted");
}

#[test]
fn rejects_id_too_long() {
    let id = "a".repeat(81);
    let err = validate_yaml(&format!("id: {id}\n")).unwrap_err().to_string();
    assert!(
        err.contains("pattern") || err.contains("id"),
        "error should mention pattern/length violation, got: {err}"
    );
}

#[test]
fn rejects_empty_id() {
    let err = validate_yaml("id: \"\"\n").unwrap_err().to_string();
    assert!(
        err.contains("pattern") || err.contains("id"),
        "error should reject empty id, got: {err}"
    );
}

#[test]
fn rejects_id_with_invalid_characters() {
    let yaml = "id: \"my service/x\"\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("pattern") || err.contains("id"),
        "error should mention pattern violation, got: {err}"
    );
}

#[test]
fn rejects_unicode_id() {
    let yaml = "id: \"мой-сервис\"\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("pattern") || err.contains("id"),
        "id pattern is ASCII-only; expected rejection, got: {err}"
    );
}

#[test]
fn rejects_non_string_id() {
    let yaml = "id: 42\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("type") || err.contains("string") || err.contains("id"),
        "error should reject non-string id, got: {err}"
    );
}

// Top-level shape =====

#[test]
fn rejects_empty_yaml() {
    // serde_yaml_ng deserializes "" as null; schema requires object.
    let err = validate_yaml("").unwrap_err().to_string();
    assert!(
        err.contains("type") || err.contains("object") || err.contains("required"),
        "empty YAML should be rejected, got: {err}"
    );
}

#[test]
fn rejects_top_level_sequence() {
    let yaml = "- id: a\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("type") || err.contains("object"),
        "top-level sequence should be rejected, got: {err}"
    );
}

#[test]
fn rejects_top_level_scalar() {
    let yaml = "just a string\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("type") || err.contains("object"),
        "top-level scalar should be rejected, got: {err}"
    );
}

// YAML parse errors =====

#[test]
fn invalid_yaml_is_a_parse_error_not_a_validation_error() {
    let yaml = "id: [unclosed\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("YAML parse error"),
        "expected a YAML parse error, got: {err}"
    );
}

#[test]
fn integer_mapping_key_is_stringified_then_fails_validation() {
    // serde_yaml_ng coerces non-string mapping keys to their string
    // representation when the target is `serde_json::Value`. So `1: foo`
    // round-trips to the object `{"1": "foo"}` and fails schema validation
    // (missing required `id`) rather than failing at parse time. This test
    // pins that behavior so a future YAML-parser swap that changes it is
    // caught immediately.
    let yaml = "1: foo\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("required") && err.contains("id"),
        "expected missing-id validation error, got: {err}"
    );
}
