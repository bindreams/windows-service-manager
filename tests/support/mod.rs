//! Shared test support: admin-precondition fixture, SCM service guard,
//! and the `SCM` label for opt-in admin-only test runs.
//!
//! Used by `tests/scm_*.rs` integration suites. Pulled in via
//! `#[path = "support/mod.rs"] mod support;` at the top of those files.

#![allow(dead_code)]
// Per-binary linkage means each integration-test binary that pulls this
// module in only consumes the parts it actually uses; suppress dead-code
// warnings for the others.

pub mod admin;
pub mod scm_guard;

#[skuld::label]
pub const SCM: skuld::Label;
