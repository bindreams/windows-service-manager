//! Round-trip sanity tests for the typify-generated types in `raw.rs`.
//!
//! `validate_yaml` already covers schema-level checks at the JSON layer.
//! These tests are the parallel check at the typify-generated Rust layer:
//! every fixture YAML must actually deserialize through the generated
//! `WsmServiceConfig` so that "schema accepts" and "Rust types accept"
//! cannot drift apart. Field-value assertions catch regressions where a
//! field disappears from the generated struct (which serde would otherwise
//! silently ignore on deserialize).

use super::WsmServiceConfig;

fn round_trip_to_json(yaml: &str) -> serde_json::Value {
    let cfg: WsmServiceConfig = serde_yaml_ng::from_str(yaml)
        .expect("typify-generated types should deserialize the fixture");
    serde_json::to_value(&cfg).expect("typify-generated types should serialize to JSON")
}

#[skuld::test]
fn deserializes_minimal_yaml() {
    let json = round_trip_to_json("id: my-service\n");
    assert_eq!(json["id"].as_str(), Some("my-service"));
}

#[skuld::test]
fn comprehensive_fixture_round_trips_with_all_fields() {
    let yaml = include_str!("../../tests/fixtures/valid-comprehensive.yaml");
    let json = round_trip_to_json(yaml);

    // Identity
    assert_eq!(json["id"].as_str(), Some("echo-server"));
    assert_eq!(json["name"].as_str(), Some("Echo Server"));
    assert_eq!(
        json["description"].as_str(),
        Some("Sample service for wsm e2e tests.")
    );

    // Process
    assert_eq!(
        json["executable"].as_str(),
        Some("C:\\Program Files\\echo-server\\echo.exe")
    );
    assert!(json["arguments"].is_array());
    assert_eq!(json["arguments"].as_array().unwrap().len(), 3);
    assert_eq!(
        json["workingdirectory"].as_str(),
        Some("C:\\ProgramData\\echo-server")
    );
    assert_eq!(json["env"].as_array().unwrap().len(), 2);

    // Lifecycle
    assert_eq!(json["startMode"].as_str(), Some("Automatic"));
    assert_eq!(json["delayedAutoStart"].as_bool(), Some(true));
    assert_eq!(
        json["depend"].as_array().unwrap()[0].as_str(),
        Some("LanmanServer")
    );

    // Failure
    assert_eq!(json["onfailure"].as_array().unwrap().len(), 5);
    assert_eq!(json["resetfailure"].as_str(), Some("1 hour"));
    assert_eq!(json["stoptimeout"].as_str(), Some("15 sec"));

    // Logging
    assert_eq!(json["log"]["mode"].as_str(), Some("append"));
    assert_eq!(
        json["log"]["logpath"].as_str(),
        Some("C:\\ProgramData\\echo-server\\logs")
    );

    // Account
    assert_eq!(
        json["serviceaccount"]["username"].as_str(),
        Some("NT AUTHORITY\\NetworkService")
    );
    assert_eq!(
        json["serviceaccount"]["allowservicelogon"].as_bool(),
        Some(false)
    );
}

#[skuld::test]
fn arguments_string_form_round_trips_as_string() {
    let yaml = include_str!("../../tests/fixtures/valid-arguments-string.yaml");
    let json = round_trip_to_json(yaml);
    assert_eq!(json["arguments"].as_str(), Some("--port 8080 --quiet"));
}
