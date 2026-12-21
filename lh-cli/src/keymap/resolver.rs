use std::collections::HashMap;

use super::{action::Action, binding};
use crate::terminal::Key;

pub struct Keymap {
    bindings: HashMap<Key, Action>,
}

impl Keymap {
    pub fn defaults() -> Self {
        let bindings = DEFAULT_BINDINGS
            .iter()
            .copied()
            .collect::<HashMap<Key, Action>>();
        Self { bindings }
    }

    pub fn resolve(&self, key: Key) -> Option<Action> {
        self.bindings.get(&key).copied()
    }

    pub fn bindings_for(&self, action: Action) -> Vec<String> {
        let mut formatted: Vec<String> = self
            .bindings
            .iter()
            .filter(|(_, bound)| **bound == action)
            .map(|(key, _)| binding::format(*key))
            .collect();
        formatted.sort();
        formatted
    }

    pub fn binding_for(&self, action: Action) -> Option<Key> {
        let mut keys: Vec<(String, Key)> = self
            .bindings
            .iter()
            .filter(|(_, bound)| **bound == action)
            .map(|(key, _)| (binding::format(*key), *key))
            .collect();
        keys.sort_by(|left, right| left.0.cmp(&right.0));
        keys.into_iter().next().map(|(_, key)| key)
    }

}

const DEFAULT_BINDINGS: &[(Key, Action)] = &[
    (Key::Enter, Action::Submit),
    (Key::ShiftEnter, Action::Newline),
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
    (Key::AltBackspace, Action::DeleteWordBackward),
    (Key::Alt('d'), Action::DeleteWordForward),
    (Key::Ctrl('u'), Action::KillLineBackward),
    (Key::Ctrl('k'), Action::KillLineForward),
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
    (Key::Ctrl('o'), Action::ToggleBrief),
    (Key::Ctrl('s'), Action::ToggleCopyMode),
    (Key::Ctrl('l'), Action::Redraw),
];
