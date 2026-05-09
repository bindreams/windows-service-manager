//! Round-trip sanity tests for the typify-generated types in `raw.rs`.
//!
//! `validate_yaml` already covers schema-level checks at the JSON layer.
//! These tests are the parallel check at the typify-generated Rust layer:
//! every fixture YAML must actually deserialize through the generated
//! `WsmServiceConfig` so that "schema accepts" and "Rust types accept"
//! cannot drift apart.

use super::WsmServiceConfig;

#[test]
fn deserializes_minimal_yaml() {
    let _: WsmServiceConfig = serde_yaml_ng::from_str("id: my-service\n")
        .expect("typify-generated types should deserialize a minimal YAML");
}

#[test]
fn deserializes_comprehensive_fixture() {
    let yaml = include_str!("../../tests/fixtures/valid-comprehensive.yaml");
    let _: WsmServiceConfig = serde_yaml_ng::from_str(yaml)
        .expect("typify-generated types should deserialize the comprehensive fixture");
}

#[test]
fn deserializes_arguments_string_fixture() {
    let yaml = include_str!("../../tests/fixtures/valid-arguments-string.yaml");
    let _: WsmServiceConfig = serde_yaml_ng::from_str(yaml)
        .expect("typify-generated types should deserialize the arguments-as-string fixture");
}
