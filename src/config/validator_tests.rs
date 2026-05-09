use super::validate_yaml;

#[test]
fn accepts_minimal_valid_yaml() {
    let yaml = "id: my-service\n";
    validate_yaml(yaml).expect("should accept a YAML with a valid id");
}

#[test]
fn rejects_missing_id() {
    let yaml = "name: My Service\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("id") || err.contains("required"),
        "error should mention missing id, got: {err}"
    );
}

#[test]
fn rejects_id_with_invalid_characters() {
    // Spaces and slashes aren't in the allowed pattern.
    let yaml = "id: \"my service/x\"\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("pattern") || err.contains("id"),
        "error should mention pattern violation, got: {err}"
    );
}

#[test]
fn rejects_id_too_long() {
    let id = "a".repeat(81);
    let yaml = format!("id: {id}\n");
    let err = validate_yaml(&yaml).unwrap_err().to_string();
    assert!(
        err.contains("pattern") || err.contains("id"),
        "error should mention pattern/length violation, got: {err}"
    );
}

#[test]
fn invalid_yaml_is_a_parse_error_not_a_validation_error() {
    let yaml = "id: [unclosed\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("YAML parse error"),
        "expected a YAML parse error, got: {err}"
    );
}
