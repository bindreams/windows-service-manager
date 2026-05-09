//! Types generated from `schema/wsm-service.schema.json` by typify's `import_types!` macro.
//!
//! Do not edit these types by hand; edit the schema and rebuild.
//!
//! Note: `crate::config::validator` *also* embeds the same schema file at
//! compile time via `include_bytes!` for runtime validation. The two paths
//! cannot diverge (both read `schema/wsm-service.schema.json` literally), but
//! the redundancy is intentional — typify produces deserialization shapes,
//! `jsonschema` produces field-pointer-anchored diagnostics.

typify::import_types!(schema = "schema/wsm-service.schema.json");

#[cfg(test)]
#[path = "raw_tests.rs"]
mod raw_tests;
