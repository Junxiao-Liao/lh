#![allow(clippy::unwrap_used, clippy::expect_used)]

use lh_cli::config::{
    ADD_KEY_ROW, ConfigEdit, ConfigOutcome, ConfigSurface, KeyRow, ScopeChoice, ScopePolicy,
};
use lh_core::WriteScope;

#[test]
fn the_scope_policy_remembers_the_first_choice() {
    let mut policy = ScopePolicy::new();
    assert!(policy.resolve(ScopeChoice::Remembered).is_err());
    assert_eq!(policy.resolve(ScopeChoice::Project).unwrap(), WriteScope::Project);
    assert_eq!(policy.resolve(ScopeChoice::Remembered).unwrap(), WriteScope::Project);
    assert_eq!(policy.resolve(ScopeChoice::Global).unwrap(), WriteScope::Global);
    assert_eq!(policy.remembered(), Some(WriteScope::Global));
}

fn text_keys() -> Vec<KeyRow> {
    vec![KeyRow {
        name: "model".to_owned(),
        value: "openrouter/one".to_owned(),
        source: None,
        options: None,
    }]
}

fn choice_keys() -> Vec<KeyRow> {
    vec![KeyRow {
        name: "theme".to_owned(),
        value: "dark".to_owned(),
        source: None,
        options: Some(vec![
            "16-color".to_owned(),
            "dark".to_owned(),
            "high-contrast".to_owned(),
            "light".to_owned(),
        ]),
    }]
}

#[test]
fn editing_a_value_with_a_remembered_scope_writes_directly() {
    let mut surface = ConfigSurface::new(text_keys(), Vec::new(), None);
    surface.start_edit();
    surface.edit_input("-v2");
    let outcome = surface.confirm_value(Some(WriteScope::Global));
    match outcome {
        ConfigOutcome::Write { key, value, scope } => {
            assert_eq!(key, "model");
            assert_eq!(value, "openrouter/one-v2");
            assert_eq!(scope, WriteScope::Global);
        }
        other => panic!("expected a write, got {other:?}"),
    }
}

#[test]
fn editing_without_a_remembered_scope_asks_for_the_scope() {
    let mut surface = ConfigSurface::new(text_keys(), Vec::new(), None);
    surface.start_edit();
    let outcome = surface.confirm_value(None);
    assert!(matches!(outcome, ConfigOutcome::None));
    assert!(surface.edit.is_some());
    let outcome = surface.confirm_scope();
    assert!(matches!(outcome, ConfigOutcome::Write { scope: WriteScope::Project, .. }));
}

#[test]
fn editing_a_choice_key_uses_filtered_selection_not_free_text() {
    let mut surface = ConfigSurface::new(choice_keys(), Vec::new(), None);
    surface.start_edit();
    assert!(matches!(surface.edit, Some(ConfigEdit::Choice { .. })));

    surface.edit_input("ligh");
    let outcome = surface.confirm_value(Some(WriteScope::Global));
    match outcome {
        ConfigOutcome::Write { key, value, scope } => {
            assert_eq!(key, "theme");
            assert_eq!(value, "light");
            assert_eq!(scope, WriteScope::Global);
        }
        other => panic!("expected a choice write, got {other:?}"),
    }
}

#[test]
fn an_unmatched_choice_filter_confirms_nothing() {
    let mut surface = ConfigSurface::new(choice_keys(), Vec::new(), None);
    surface.start_edit();
    surface.edit_input("nonexistent");
    let outcome = surface.confirm_value(Some(WriteScope::Project));
    assert!(matches!(outcome, ConfigOutcome::None));
    assert!(matches!(surface.edit, Some(ConfigEdit::Choice { .. })));
}

#[test]
fn cancel_closes_the_edit_then_the_surface() {
    let mut surface = ConfigSurface::new(text_keys(), Vec::new(), None);
    surface.start_edit();
    assert!(matches!(surface.cancel(), ConfigOutcome::None));
    assert!(surface.edit.is_none());
    assert!(matches!(surface.cancel(), ConfigOutcome::Close));
}

#[test]
fn the_add_key_row_opens_a_name_then_value_then_scope_flow() {
    let mut surface = ConfigSurface::new(
        vec![KeyRow {
            name: ADD_KEY_ROW.to_owned(),
            value: String::new(),
            source: None,
            options: None,
        }],
        Vec::new(),
        None,
    );
    surface.start_edit();
    for character in "subagents.external.codex.command".chars() {
        surface.edit_input(&character.to_string());
    }
    assert!(matches!(surface.confirm_value(None), ConfigOutcome::None));
    for character in "codex-acp".chars() {
        surface.edit_input(&character.to_string());
    }
    assert!(matches!(surface.confirm_value(None), ConfigOutcome::None));
    let outcome = surface.confirm_scope();
    assert!(matches!(
        outcome,
        ConfigOutcome::Write { ref key, ref value, scope: WriteScope::Project }
            if key == "subagents.external.codex.command" && value == "codex-acp"
    ));
}

#[test]
fn an_empty_new_key_name_confirms_nothing() {
    let mut surface = ConfigSurface::new(
        vec![KeyRow {
            name: ADD_KEY_ROW.to_owned(),
            value: String::new(),
            source: None,
            options: None,
        }],
        Vec::new(),
        None,
    );
    surface.start_edit();
    assert!(matches!(surface.confirm_value(None), ConfigOutcome::None));
    assert!(surface.edit.is_none());
}
