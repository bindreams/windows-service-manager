use super::{collect_warnings, compiled_validator, parse_yaml, validate_yaml};

// Schema-compile canary =====
// If this test fails, the embedded schema regressed.

#[skuld::test]
fn embedded_schema_compiles_as_draft7() {
    let _ = compiled_validator();
}

// Happy path =====

#[skuld::test]
fn accepts_minimal_valid_yaml() {
    let yaml = "id: my-service\n";
    validate_yaml(yaml).expect("should accept a YAML with a valid id");
}

// Required-field rejections =====

#[skuld::test]
fn rejects_missing_id() {
    let yaml = "name: My Service\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("id") || err.contains("required"),
        "error should mention missing id, got: {err}"
    );
}

// `id` pattern boundaries =====

#[skuld::test]
fn accepts_id_at_min_length_one() {
    validate_yaml("id: a\n").expect("single-char id should be accepted");
}

#[skuld::test]
fn accepts_id_at_max_length_eighty() {
    let id = "a".repeat(80);
    validate_yaml(&format!("id: {id}\n")).expect("80-char id should be accepted");
}

#[skuld::test]
fn rejects_id_too_long() {
    let id = "a".repeat(81);
    let err = validate_yaml(&format!("id: {id}\n")).unwrap_err().to_string();
    assert!(
        err.contains("pattern") || err.contains("id"),
        "error should mention pattern/length violation, got: {err}"
    );
}

#[skuld::test]
fn rejects_empty_id() {
    let err = validate_yaml("id: \"\"\n").unwrap_err().to_string();
    assert!(
        err.contains("pattern") || err.contains("id"),
        "error should reject empty id, got: {err}"
    );
}

#[skuld::test]
fn rejects_id_with_invalid_characters() {
    let yaml = "id: \"my service/x\"\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("pattern") || err.contains("id"),
        "error should mention pattern violation, got: {err}"
    );
}

#[skuld::test]
fn rejects_unicode_id() {
    let yaml = "id: \"мой-сервис\"\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("pattern") || err.contains("id"),
        "id pattern is ASCII-only; expected rejection, got: {err}"
    );
}

#[skuld::test]
fn rejects_non_string_id() {
    let yaml = "id: 42\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("type") || err.contains("string") || err.contains("id"),
        "error should reject non-string id, got: {err}"
    );
}

// Top-level shape =====

#[skuld::test]
fn rejects_empty_yaml() {
    // serde_yaml_ng deserializes "" as null; schema requires object.
    let err = validate_yaml("").unwrap_err().to_string();
    assert!(
        err.contains("type") || err.contains("object") || err.contains("required"),
        "empty YAML should be rejected, got: {err}"
    );
}

#[skuld::test]
fn rejects_top_level_sequence() {
    let yaml = "- id: a\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("type") || err.contains("object"),
        "top-level sequence should be rejected, got: {err}"
    );
}

#[skuld::test]
fn rejects_top_level_scalar() {
    let yaml = "just a string\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("type") || err.contains("object"),
        "top-level scalar should be rejected, got: {err}"
    );
}

// Unimplemented-field warnings =====

#[skuld::test]
fn no_warnings_for_minimal_yaml() {
    let value = parse_yaml("id: a\n").unwrap();
    assert!(collect_warnings(&value).is_empty());
}

#[skuld::test]
fn warns_on_top_level_unimplemented_field() {
    let value = parse_yaml("id: a\npriority: Normal\n").unwrap();
    let warnings = collect_warnings(&value);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].path, "/priority");
    assert!(warnings[0].message.contains("not implemented in v1"));
}

#[skuld::test]
fn warns_on_each_unimplemented_field() {
    let value = parse_yaml(
        "id: a\npriority: Normal\ninteractive: true\nbeeponshutdown: false\n",
    )
    .unwrap();
    let mut paths: Vec<_> = collect_warnings(&value)
        .into_iter()
        .map(|w| w.path)
        .collect();
    paths.sort();
    assert_eq!(
        paths,
        vec![
            "/beeponshutdown".to_string(),
            "/interactive".to_string(),
            "/priority".to_string(),
        ]
    );
}

#[skuld::test]
fn warns_on_nested_unimplemented_field() {
    let value = parse_yaml(
        "id: a\nlog:\n  mode: append\n  logpath: C:\\logs\n  sizeThreshold: \"10MB\"\n",
    )
    .unwrap();
    let warnings = collect_warnings(&value);
    assert_eq!(warnings.len(), 1, "got: {warnings:?}");
    assert_eq!(warnings[0].path, "/log/sizeThreshold");
}

#[skuld::test]
fn warns_on_hooks() {
    let value = parse_yaml(
        "id: a\nprestart:\n  executable: foo.exe\n",
    )
    .unwrap();
    let warnings = collect_warnings(&value);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].path, "/prestart");
}

#[skuld::test]
fn warns_on_each_log_rotation_field() {
    // Every log.* rotation field has x-wsm-implemented: false in the schema.
    // Verify that each one individually triggers a warning, so a future
    // schema reorganization that silently drops the annotation gets caught.
    for field in [
        "sizeThreshold",
        "keepFiles",
        "period",
        "pattern",
        "autoRollAtTime",
        "zipOlderThanNumDays",
        "zipDateFormat",
    ] {
        let yaml = match field {
            "keepFiles" | "period" | "zipOlderThanNumDays" => {
                format!("id: a\nlog:\n  mode: append\n  {field}: 5\n")
            }
            _ => format!("id: a\nlog:\n  mode: append\n  {field}: \"value\"\n"),
        };
        let value = parse_yaml(&yaml).unwrap();
        let warnings = collect_warnings(&value);
        let path = format!("/log/{field}");
        assert!(
            warnings.iter().any(|w| w.path == path),
            "expected warning for /log/{field}, got: {warnings:?}"
        );
    }
}

#[skuld::test]
fn warns_on_each_top_level_unimplemented_field() {
    // Belt-and-suspenders catch for the full set of x-wsm-implemented: false
    // fields at the root.
    for (key, sample) in [
        ("priority", "Normal"),
        ("interactive", "true"),
        ("beeponshutdown", "false"),
        ("preshutdown", "true"),
        ("preshutdownTimeout", "\"30 sec\""),
        ("securityDescriptor", "\"D:(A;;GA;;;SY)\""),
        ("stopexecutable", "C:\\\\Windows\\\\notepad.exe"),
    ] {
        let yaml = format!("id: a\n{key}: {sample}\n");
        let value = parse_yaml(&yaml).unwrap();
        let warnings = collect_warnings(&value);
        let path = format!("/{key}");
        assert!(
            warnings.iter().any(|w| w.path == path),
            "expected warning for /{key}, got: {warnings:?}"
        );
    }
}

#[skuld::test]
fn no_warnings_for_implemented_fields_in_comprehensive_fixture() {
    let yaml = include_str!("../../tests/fixtures/valid-comprehensive.yaml");
    let value = parse_yaml(yaml).unwrap();
    let warnings = collect_warnings(&value);
    assert!(
        warnings.is_empty(),
        "Medium-MVP fixture should produce no warnings; got: {warnings:?}"
    );
}

// YAML parse errors =====

#[skuld::test]
fn invalid_yaml_is_a_parse_error_not_a_validation_error() {
    let yaml = "id: [unclosed\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("YAML parse error"),
        "expected a YAML parse error, got: {err}"
    );
}

// Medium-MVP field validation =====

#[skuld::test]
fn accepts_comprehensive_fixture() {
    let yaml = include_str!("../../tests/fixtures/valid-comprehensive.yaml");
    validate_yaml(yaml).expect("comprehensive Medium-MVP fixture should validate");
}

#[skuld::test]
fn accepts_arguments_as_single_string() {
    let yaml = include_str!("../../tests/fixtures/valid-arguments-string.yaml");
    validate_yaml(yaml).expect("arguments accepts a single string per WinSW compat");
}

#[skuld::test]
fn accepts_arguments_as_list() {
    let yaml = "id: a\nexecutable: x.exe\narguments:\n  - --port\n  - \"8080\"\n";
    validate_yaml(yaml).expect("arguments accepts a list of strings");
}

#[skuld::test]
fn rejects_unknown_start_mode() {
    let yaml = "id: a\nstartMode: Sometime\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("startMode") || err.contains("enum"),
        "should reject invalid startMode, got: {err}"
    );
}

#[skuld::test]
fn rejects_non_boolean_delayed_auto_start() {
    let yaml = "id: a\ndelayedAutoStart: \"yes\"\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("boolean") || err.contains("type") || err.contains("delayedAutoStart"),
        "should reject string for delayedAutoStart (yes/no aren't booleans in YAML 1.2), got: {err}"
    );
}

#[skuld::test]
fn rejects_env_missing_value() {
    let yaml = "id: a\nenv:\n  - name: PORT\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("value") || err.contains("required"),
        "env entry without `value` should be rejected, got: {err}"
    );
}

#[skuld::test]
fn rejects_env_with_extra_field() {
    // env entries are `additionalProperties: false`; an unknown key should fail.
    let yaml = "id: a\nenv:\n  - name: PORT\n    value: '8080'\n    sensitive: true\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("additional") || err.contains("sensitive"),
        "env entry with unknown field should be rejected, got: {err}"
    );
}

#[skuld::test]
fn rejects_onfailure_action_invalid() {
    let yaml = "id: a\nonfailure:\n  - action: panic\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("action") || err.contains("enum"),
        "should reject unknown onfailure action, got: {err}"
    );
}

#[skuld::test]
fn accepts_more_than_three_onfailure_actions() {
    // Headline feature: SCM caps at 3, wsm runs the chain in the wrapper.
    // The schema must not impose a length cap.
    let yaml = r#"id: a
onfailure:
  - action: restart
    delay: 10 sec
  - action: restart
    delay: 20 sec
  - action: restart
    delay: 1 min
  - action: restart
    delay: 5 min
  - action: none
"#;
    validate_yaml(yaml).expect("should accept 5-action onfailure chain");
}

#[skuld::test]
fn root_accepts_arbitrary_unknown_top_level_fields() {
    // Top-level `additionalProperties: true` is unrestricted: any unknown key
    // passes, including but not limited to the conventional `x-wsm-*` prefix.
    // The prefix is a documentation convention, not a schema-enforced rule.
    let yaml = "id: a\nx-wsm-future-feature: hello\nentirely-unrelated: ok\n";
    validate_yaml(yaml).expect("unknown root fields should be allowed for forward compatibility");
}

#[skuld::test]
fn rejects_unknown_log_mode() {
    let yaml = "id: a\nlog:\n  mode: \"flush\"\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("mode") || err.contains("enum"),
        "should reject unknown log.mode, got: {err}"
    );
}

#[skuld::test]
fn rejects_unknown_log_field() {
    // log.additionalProperties is false; unknown fields under log are rejected.
    let yaml = "id: a\nlog:\n  mode: append\n  rotateAt: 03:00\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("additional") || err.contains("rotateAt"),
        "should reject unknown log field, got: {err}"
    );
}

#[skuld::test]
fn accepts_each_priority_value() {
    for value in [
        "Idle",
        "BelowNormal",
        "Normal",
        "AboveNormal",
        "High",
        "RealTime",
    ] {
        let yaml = format!("id: a\npriority: {value}\n");
        validate_yaml(&yaml)
            .unwrap_or_else(|e| panic!("priority {value:?} should be accepted: {e}"));
    }
}

#[skuld::test]
fn rejects_lowercase_priority() {
    // WinSW canonical priority values are TitleCase (matches .NET ProcessPriorityClass).
    let yaml = "id: a\npriority: normal\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("priority") || err.contains("enum"),
        "should reject lowercase priority, got: {err}"
    );
}

#[skuld::test]
fn accepts_empty_depend_list() {
    let yaml = "id: a\ndepend: []\n";
    validate_yaml(yaml).expect("empty `depend` should be allowed (no service dependencies)");
}

#[skuld::test]
fn rejects_hook_missing_executable() {
    let yaml = "id: a\nprestart:\n  arguments: --warmup\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("executable") || err.contains("required"),
        "hook without `executable` should be rejected, got: {err}"
    );
}

#[skuld::test]
fn accepts_full_hook_command() {
    let yaml = r#"id: a
prestart:
  executable: C:\Windows\System32\reg.exe
  arguments:
    - query
    - HKLM\SOFTWARE\Foo
  workingdirectory: C:\Temp
  timeout: 10 sec
  stdoutPath: C:\logs\prestart.out
  stderrPath: C:\logs\prestart.err
"#;
    validate_yaml(yaml).expect("full hookCommand shape should validate");
}

#[skuld::test]
fn accepts_preshutdown_boolean() {
    let yaml = "id: a\npreshutdown: true\n";
    validate_yaml(yaml).expect("`preshutdown` should accept a boolean");
}

#[skuld::test]
fn rejects_preshutdown_string() {
    // preshutdown is now a strict boolean; the time-span lives in preshutdownTimeout.
    let yaml = "id: a\npreshutdown: \"15 sec\"\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("preshutdown") || err.contains("boolean") || err.contains("type"),
        "preshutdown as a string should now be rejected, got: {err}"
    );
}

#[skuld::test]
fn accepts_preshutdown_timeout_string() {
    let yaml = "id: a\npreshutdownTimeout: 90 sec\n";
    validate_yaml(yaml).expect("preshutdownTimeout should accept a time-span string");
}

#[skuld::test]
fn rejects_serviceaccount_extra_field() {
    // serviceaccount is `additionalProperties: false`; only the documented
    // subfields are allowed (no `password` either — it's never written to YAML).
    let yaml = r#"id: a
serviceaccount:
  username: foo
  password: secret
"#;
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("additional") || err.contains("password"),
        "serviceaccount.password should be rejected (passwords never live in YAML), got: {err}"
    );
}

#[skuld::test]
fn rejects_onfailure_missing_action() {
    let yaml = "id: a\nonfailure:\n  - delay: 30 sec\n";
    let err = validate_yaml(yaml).unwrap_err().to_string();
    assert!(
        err.contains("action") || err.contains("required"),
        "onfailure entry without `action` should be rejected, got: {err}"
    );
}

#[skuld::test]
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
