use std::collections::HashMap;

use super::action::Action;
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
        if let Key::CtrlShift(character) = key {
            return self
                .bindings
                .get(&Key::CtrlShift(character))
                .or_else(|| self.bindings.get(&Key::Ctrl(character)))
                .copied();
        }
        self.bindings.get(&key).copied()
    }
}

const DEFAULT_BINDINGS: &[(Key, Action)] = &[
    (Key::Enter, Action::Submit),
    (Key::ShiftEnter, Action::Newline),
    (Key::AltEnter, Action::Newline),
    (Key::Esc, Action::Cancel),
    (Key::Ctrl('c'), Action::Interrupt),
    (Key::Up, Action::CursorUp),
    (Key::Down, Action::CursorDown),
    (Key::Left, Action::CursorLeft),
    (Key::Right, Action::CursorRight),
    (Key::CtrlLeft, Action::CursorWordLeft),
    (Key::CtrlRight, Action::CursorWordRight),
    (Key::AltLeft, Action::CursorWordLeft),
    (Key::AltRight, Action::CursorWordRight),
    (Key::Home, Action::CursorHome),
    (Key::End, Action::CursorEnd),
    (Key::CtrlHome, Action::CursorBufferStart),
    (Key::CtrlEnd, Action::CursorBufferEnd),
    (Key::Backspace, Action::DeleteBackward),
    (Key::Delete, Action::DeleteForward),
    (Key::CtrlBackspace, Action::DeleteWordBackward),
    (Key::AltBackspace, Action::DeleteWordBackward),
    (Key::Ctrl('w'), Action::DeleteWordBackward),
    (Key::Ctrl('h'), Action::DeleteWordBackward),
    (Key::CtrlDelete, Action::DeleteWordForward),
    (Key::AltDelete, Action::DeleteWordForward),
    (Key::Alt('d'), Action::DeleteWordForward),
    (Key::Alt('D'), Action::DeleteWordForward),
    (Key::Ctrl('z'), Action::Undo),
    (Key::Ctrl('y'), Action::Redo),
    (Key::CtrlShift('z'), Action::Redo),
    (Key::PageUp, Action::PageUp),
    (Key::PageDown, Action::PageDown),
    (Key::Tab, Action::Complete),
    (Key::BackTab, Action::CycleMode),
    (Key::Ctrl('b'), Action::BackgroundTask),
    (Key::Ctrl('o'), Action::ToggleBrief),
];
