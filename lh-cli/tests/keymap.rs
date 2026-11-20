#![allow(clippy::unwrap_used, clippy::expect_used)]

use lh_cli::keymap::{Action, Keymap, format, parse};
use lh_cli::terminal::Key;

#[test]
fn defaults_resolve_the_core_bindings() {
    let keymap = Keymap::defaults();
    assert_eq!(keymap.resolve(Key::Enter), Some(Action::Submit));
    assert_eq!(keymap.resolve(Key::Ctrl('c')), Some(Action::Interrupt));
    assert_eq!(keymap.resolve(Key::Esc), Some(Action::Cancel));
    assert_eq!(keymap.resolve(Key::BackTab), Some(Action::CycleMode));
}

#[test]
fn an_override_rebinds_an_action() {
    let keymap = Keymap::defaults().with_overrides(r#"{"submit": "ctrl+s"}"#);
    assert_eq!(keymap.resolve(Key::Ctrl('s')), Some(Action::Submit));
    assert_eq!(keymap.resolve(Key::Enter), None);
    assert!(keymap.diagnostics().is_empty());
}

#[test]
fn a_conflicting_override_keeps_the_previous_binding() {
    let keymap = Keymap::defaults().with_overrides(r#"{"submit": "ctrl+c"}"#);
    assert_eq!(keymap.resolve(Key::Ctrl('c')), Some(Action::Interrupt));
    assert_eq!(keymap.resolve(Key::Enter), Some(Action::Submit));
    assert_eq!(keymap.diagnostics().len(), 1);
}

#[test]
fn an_unknown_action_or_bad_binding_is_diagnosed() {
    let keymap = Keymap::defaults().with_overrides(r#"{"teleport": "ctrl+t", "submit": "not-a-key"}"#);
    assert_eq!(keymap.diagnostics().len(), 2);
    assert_eq!(keymap.resolve(Key::Enter), Some(Action::Submit));
}

#[test]
fn bindings_parse_and_format_round_trip() {
    for text in ["ctrl+x", "alt+enter", "shift+tab", "f1", "pageup", "enter", "esc"] {
        let key = parse(text).unwrap();
        let formatted = format(key);
        assert_eq!(parse(&formatted), Some(key), "{text} -> {formatted}");
    }
    assert_eq!(parse("ctrl+"), None);
    assert_eq!(parse("ctrl+unknownkey"), None);
}