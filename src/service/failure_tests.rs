use std::time::Duration;

use super::{OnFailureAction, parse_onfailure, parse_resetfailure};
use crate::config::validator::parse_yaml;

#[skuld::test]
fn parse_onfailure_empty_when_absent() {
    let v = parse_yaml("id: a\n").unwrap();
    assert_eq!(parse_onfailure(&v), Vec::<OnFailureAction>::new());
}

#[skuld::test]
fn parse_onfailure_restart_with_delay() {
    let yaml = "id: a\nonfailure:\n  - action: restart\n    delay: 30 sec\n";
    let v = parse_yaml(yaml).unwrap();
    assert_eq!(
        parse_onfailure(&v),
        vec![OnFailureAction::Restart {
            delay: Duration::from_secs(30)
        }]
    );
}

#[skuld::test]
fn parse_onfailure_none_terminal() {
    let yaml = "id: a\nonfailure:\n  - action: none\n";
    let v = parse_yaml(yaml).unwrap();
    assert_eq!(parse_onfailure(&v), vec![OnFailureAction::None]);
}

#[skuld::test]
fn parse_onfailure_reboot() {
    let yaml = "id: a\nonfailure:\n  - action: reboot\n    delay: 5 sec\n";
    let v = parse_yaml(yaml).unwrap();
    assert_eq!(
        parse_onfailure(&v),
        vec![OnFailureAction::Reboot {
            delay: Duration::from_secs(5)
        }]
    );
}

#[skuld::test]
fn parse_onfailure_supports_more_than_three_actions() {
    // Headline feature: SCM's catalogue effectively caps at three; the
    // wrapper-level chain has no such limit.
    let yaml = r#"id: a
onfailure:
  - action: restart
    delay: 10 sec
  - action: restart
    delay: 30 sec
  - action: restart
    delay: 1 min
  - action: restart
    delay: 5 min
  - action: none
"#;
    let v = parse_yaml(yaml).unwrap();
    let chain = parse_onfailure(&v);
    assert_eq!(chain.len(), 5);
    assert!(matches!(chain[4], OnFailureAction::None));
}

#[skuld::test]
fn parse_onfailure_missing_delay_defaults_to_zero() {
    let yaml = "id: a\nonfailure:\n  - action: restart\n";
    let v = parse_yaml(yaml).unwrap();
    assert_eq!(
        parse_onfailure(&v),
        vec![OnFailureAction::Restart {
            delay: Duration::ZERO
        }]
    );
}

#[skuld::test]
fn parse_resetfailure_returns_duration() {
    let yaml = "id: a\nresetfailure: 1 hour\n";
    let v = parse_yaml(yaml).unwrap();
    assert_eq!(parse_resetfailure(&v), Some(Duration::from_secs(3600)));
}

#[skuld::test]
fn parse_resetfailure_absent_returns_none() {
    let yaml = "id: a\n";
    let v = parse_yaml(yaml).unwrap();
    assert_eq!(parse_resetfailure(&v), None);
}
