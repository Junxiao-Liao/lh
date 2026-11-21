//! The resolved keymap: default bindings plus user overrides. A conflicting
//! override is diagnosed and refused, keeping the previous binding; the map
//! always resolves every key to at most one action.

use std::collections::HashMap;

use rust_i18n::t;

use super::{
    action::Action,
    binding,
    strings::{CONFLICT, INVALID_BINDING, UNKNOWN_ACTION},
};
use crate::terminal::Key;

pub struct Keymap {
    bindings: HashMap<Key, Action>,
    diagnostics: Vec<String>,
}

impl Keymap {
    pub fn defaults() -> Self {
        let bindings = DEFAULT_BINDINGS
            .iter()
            .copied()
            .collect::<HashMap<Key, Action>>();
        Self {
            bindings,
            diagnostics: Vec::new(),
        }
    }

    /// Applies a `keymap.overrides` JSON object. Invalid entries and conflicts
    /// produce diagnostics and leave the previous binding in place.
    pub fn with_overrides(mut self, overrides: &str) -> Self {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(overrides) else {
            return self;
        };
        let Some(entries) = value.as_object() else {
            return self;
        };
        for (name, binding_value) in entries {
            let Some(action) = Action::from_name(name) else {
                self.diagnostics
                    .push(t!(UNKNOWN_ACTION, action = name.as_str()).to_string());
                continue;
            };
            let Some(text) = binding_value.as_str() else {
                self.diagnostics
                    .push(t!(INVALID_BINDING, action = name.as_str(), binding = "").to_string());
                continue;
            };
            let Some(key) = binding::parse(text) else {
                self.diagnostics
                    .push(t!(INVALID_BINDING, action = name.as_str(), binding = text).to_string());
                continue;
            };
            if let Some(existing) = self.bindings.get(&key)
                && *existing != action {
                    self.diagnostics.push(
                        t!(
                            CONFLICT,
                            binding = text,
                            action = existing.name()
                        )
                        .to_string(),
                    );
                    continue;
                }
            self.bindings.retain(|_, bound| *bound != action);
            self.bindings.insert(key, action);
        }
        self
    }

    pub fn resolve(&self, key: Key) -> Option<Action> {
        self.bindings.get(&key).copied()
    }

    pub fn binding_for(&self, action: Action) -> Option<Key> {
        self.bindings
            .iter()
            .find(|(_, bound)| **bound == action)
            .map(|(key, _)| *key)
    }

    pub fn diagnostics(&self) -> &[String] {
        &self.diagnostics
    }
}

const DEFAULT_BINDINGS: &[(Key, Action)] = &[
    (Key::Enter, Action::Submit),
    (Key::Ctrl('j'), Action::Newline),
    (Key::AltEnter, Action::Newline),
    (Key::Esc, Action::Cancel),
    (Key::Ctrl('c'), Action::Interrupt),
    (Key::Ctrl('d'), Action::Quit),
    (Key::Up, Action::CursorUp),
    (Key::Down, Action::CursorDown),
    (Key::Left, Action::CursorLeft),
    (Key::Right, Action::CursorRight),
    (Key::CtrlLeft, Action::CursorWordLeft),
    (Key::CtrlRight, Action::CursorWordRight),
    (Key::Alt('b'), Action::CursorWordLeft),
    (Key::Alt('f'), Action::CursorWordRight),
    (Key::Home, Action::CursorHome),
    (Key::End, Action::CursorEnd),
    (Key::Ctrl('a'), Action::CursorHome),
    (Key::Ctrl('e'), Action::CursorEnd),
    (Key::Backspace, Action::DeleteBackward),
    (Key::Delete, Action::DeleteForward),
    (Key::Ctrl('w'), Action::DeleteWordBackward),
    (Key::CtrlBackspace, Action::DeleteWordBackward),
    (Key::Ctrl('p'), Action::HistoryPrevious),
    (Key::Ctrl('n'), Action::HistoryNext),
    (Key::Ctrl('z'), Action::Undo),
    (Key::Ctrl('y'), Action::Redo),
    (Key::ShiftUp, Action::ScrollUp),
    (Key::ShiftDown, Action::ScrollDown),
    (Key::PageUp, Action::PageUp),
    (Key::PageDown, Action::PageDown),
    (Key::CtrlPageDown, Action::NextTab),
    (Key::CtrlPageUp, Action::PreviousTab),
    (Key::AltRight, Action::NextTab),
    (Key::AltLeft, Action::PreviousTab),
    (Key::Alt('w'), Action::CloseTab),
    (Key::Tab, Action::Complete),
    (Key::BackTab, Action::CycleMode),
    (Key::Function(1), Action::ToggleHelp),
    (Key::Ctrl('r'), Action::ReviewDiff),
    (Key::Ctrl('b'), Action::BackgroundTask),
];