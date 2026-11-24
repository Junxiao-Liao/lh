#![allow(clippy::unwrap_used, clippy::expect_used)]

use lh_cli::commands::{find, parse, registry};

#[test]
fn the_registry_exposes_only_implemented_commands() {
    let names: Vec<&str> = registry().iter().map(|command| command.name).collect();
    for present in ["login", "logout", "model", "config", "session", "new", "resume", "tree", "plan", "btw", "compact", "context", "theme", "help", "copy", "subtask", "workflow"] {
        assert!(names.contains(&present), "{present} must be registered");
    }
    for absent in ["fork", "clone", "export", "sandbox", "backend", "name", "quit"] {
        assert!(!names.contains(&absent), "{absent} must stay hidden until its mechanism exists");
        assert!(find(absent).is_none());
    }
}

#[test]
fn parsing_splits_name_and_arguments() {
    let invocation = parse("/session abc-123").unwrap();
    assert_eq!(invocation.name, "session");
    assert_eq!(invocation.args, "abc-123");
    assert_eq!(parse("/help").unwrap().args, "");
    assert!(parse("ordinary prompt").is_none());
    assert_eq!(parse("/theme dark").unwrap().name, "theme");
}

#[test]
fn an_unknown_command_is_not_found() {
    assert!(find("teleport").is_none());
}