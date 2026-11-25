#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use lh_cli::app::effect::Effect;
use lh_cli::app::update::{Event, update};
use lh_cli::commands::{find, parse, registry};
use lh_cli::terminal::{Input, Key};

#[test]
fn the_registry_exposes_only_implemented_commands() {
    let names: Vec<&str> = registry().iter().map(|command| command.name).collect();
    for present in [
        "login", "logout", "model", "config", "session", "new", "resume", "tree", "plan", "btw",
        "compact", "context", "help", "copy", "learn-auto", "subtask", "workflow", "research",
        "reload",
    ] {
        assert!(names.contains(&present), "{present} must be registered");
    }
    for absent in [
        "theme", "fork", "clone", "export", "sandbox", "backend", "name", "quit",
    ] {
        assert!(!names.contains(&absent), "{absent} must stay absent");
        assert!(find(absent).is_none());
    }
}

#[test]
fn reload_command_emits_effect_when_idle_and_blocks_while_busy() {
    let mut state = common::test_state();
    state.sessions.get_mut("test").unwrap().composer.insert("/reload");
    let effects = update(&mut state, Event::Input(Input::Key(Key::Enter)));
    assert!(matches!(effects.as_slice(), [Effect::ReloadExtensions]));

    state.sessions.get_mut("test").unwrap().running_turn = true;
    state.sessions.get_mut("test").unwrap().composer.insert("/reload");
    let busy_effects = update(&mut state, Event::Input(Input::Key(Key::Enter)));
    assert!(busy_effects.is_empty());
    assert_eq!(
        state.status_message.as_deref(),
        Some("cannot reload extensions while a turn runs")
    );
}

#[test]
fn parsing_splits_name_and_arguments() {
    let invocation = parse("/session abc-123").unwrap();
    assert_eq!(invocation.name, "session");
    assert_eq!(invocation.args, "abc-123");
    assert_eq!(parse("/help").unwrap().args, "");
    assert!(parse("ordinary prompt").is_none());
}

#[test]
fn an_unknown_command_is_not_found() {
    assert!(find("teleport").is_none());
    assert!(find("theme").is_none());
}

#[test]
fn submitting_theme_command_reports_unknown_command() {
    let mut state = common::test_state();
    state.sessions.get_mut("test").unwrap().composer.insert("/theme light");

    let effects = update(&mut state, Event::Input(Input::Key(Key::Enter)));
    assert!(effects.is_empty());
    assert_eq!(state.status_message.as_deref(), Some("unknown command /theme"));
}
