//! Unit tests for the wrapper's pure helpers. The full lifecycle (SCM
//! dispatch, child spawn, stop signal) is exercised by admin-required
//! integration tests in `tests/scm_*.rs`.

use std::path::PathBuf;

use tempfile::TempDir;

use super::{SpawnPlan, parse_winsw_timespan};
use crate::config::validator;
use crate::index::Index;
use std::time::Duration;

fn parse(yaml: &str) -> serde_json::Value {
    validator::parse_yaml(yaml).expect("valid YAML")
}

#[skuld::test]
fn spawn_plan_arguments_as_array() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());

    let v = parse("id: svc\nexecutable: C:\\bin\\app.exe\narguments:\n  - --port\n  - \"8080\"\n");
    let plan = SpawnPlan::from_yaml("svc", &v, &idx).unwrap();
    assert_eq!(plan.executable, PathBuf::from("C:\\bin\\app.exe"));
    assert_eq!(plan.arguments.len(), 2);
    assert_eq!(plan.arguments[0], "--port");
    assert_eq!(plan.arguments[1], "8080");
}

#[skuld::test]
fn spawn_plan_arguments_as_string_splits_on_whitespace() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());

    let v = parse("id: svc\nexecutable: a.exe\narguments: \"--port 8080 --quiet\"\n");
    let plan = SpawnPlan::from_yaml("svc", &v, &idx).unwrap();
    assert_eq!(
        plan.arguments,
        vec![
            std::ffi::OsString::from("--port"),
            std::ffi::OsString::from("8080"),
            std::ffi::OsString::from("--quiet"),
        ]
    );
}

#[skuld::test]
fn spawn_plan_env_extracted() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());

    let v = parse(
        "id: svc\nexecutable: a.exe\nenv:\n  - name: PORT\n    value: \"8080\"\n  - name: HOST\n    value: localhost\n",
    );
    let plan = SpawnPlan::from_yaml("svc", &v, &idx).unwrap();
    let map: std::collections::HashMap<_, _> = plan.env.into_iter().collect();
    assert_eq!(map.get(&std::ffi::OsString::from("PORT")).unwrap(), "8080");
    assert_eq!(
        map.get(&std::ffi::OsString::from("HOST")).unwrap(),
        "localhost"
    );
}

#[skuld::test]
fn spawn_plan_log_paths_default_to_per_service_dir() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());

    let v = parse("id: svc\nexecutable: a.exe\n");
    let plan = SpawnPlan::from_yaml("svc", &v, &idx).unwrap();
    assert_eq!(plan.stdout_path, idx.service_dir("svc").join("svc.out.log"));
    assert_eq!(plan.stderr_path, idx.service_dir("svc").join("svc.err.log"));
}

#[skuld::test]
fn spawn_plan_log_paths_use_logpath_from_yaml() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());

    let v =
        parse("id: svc\nexecutable: a.exe\nlog:\n  mode: append\n  logpath: C:\\custom\\logs\n");
    let plan = SpawnPlan::from_yaml("svc", &v, &idx).unwrap();
    assert_eq!(
        plan.stdout_path,
        PathBuf::from("C:\\custom\\logs\\svc.out.log")
    );
    assert_eq!(
        plan.stderr_path,
        PathBuf::from("C:\\custom\\logs\\svc.err.log")
    );
}

#[skuld::test]
fn spawn_plan_workingdirectory_extracted() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());

    let v = parse("id: svc\nexecutable: a.exe\nworkingdirectory: C:\\app\n");
    let plan = SpawnPlan::from_yaml("svc", &v, &idx).unwrap();
    assert_eq!(plan.workingdirectory, Some(PathBuf::from("C:\\app")));
}

#[skuld::test]
fn timespan_seconds_minutes_hours_days() {
    assert_eq!(
        parse_winsw_timespan("15 sec"),
        Some(Duration::from_secs(15))
    );
    assert_eq!(
        parse_winsw_timespan("5 min"),
        Some(Duration::from_secs(5 * 60))
    );
    assert_eq!(
        parse_winsw_timespan("1 hour"),
        Some(Duration::from_secs(3600))
    );
    assert_eq!(
        parse_winsw_timespan("2 days"),
        Some(Duration::from_secs(2 * 86400))
    );
}

#[skuld::test]
fn timespan_milliseconds() {
    assert_eq!(
        parse_winsw_timespan("500 ms"),
        Some(Duration::from_millis(500))
    );
}

#[skuld::test]
fn timespan_unit_aliases_are_case_insensitive() {
    assert_eq!(
        parse_winsw_timespan("30 SECONDS"),
        Some(Duration::from_secs(30))
    );
    assert_eq!(
        parse_winsw_timespan("3 Hours"),
        Some(Duration::from_secs(3 * 3600))
    );
}

#[skuld::test]
fn timespan_rejects_garbage() {
    assert_eq!(parse_winsw_timespan(""), None);
    assert_eq!(parse_winsw_timespan("forever"), None);
    assert_eq!(parse_winsw_timespan("15"), None); // no unit
    assert_eq!(parse_winsw_timespan("15 lightyears"), None);
}

#[skuld::test]
fn spawn_plan_errors_when_executable_missing() {
    let tmp = TempDir::new().unwrap();
    let idx = Index::new(tmp.path().to_path_buf());

    let v = parse("id: svc\n");
    let err = SpawnPlan::from_yaml("svc", &v, &idx)
        .unwrap_err()
        .to_string();
    assert!(err.contains("executable"));
}
