//! Maps crossterm events onto the input vocabulary. Key releases are ignored
//! so terminals that report press and release (Kitty protocol) do not double
//! every keystroke.

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use super::key::{Input, Key};

pub fn decode(event: Event) -> Option<Input> {
    match event {
        Event::Key(key) => decode_key(key).map(Input::Key),
        Event::Paste(text) => Some(Input::Paste(text)),
        Event::Resize(width, height) => Some(Input::Resize(width, height)),
        Event::FocusGained => Some(Input::Focus(true)),
        Event::FocusLost => Some(Input::Focus(false)),
        Event::Mouse(_) => None,
    }
}

fn decode_key(key: KeyEvent) -> Option<Key> {
    if key.kind == KeyEventKind::Release {
        return None;
    }
    let modifiers = key.modifiers;
    let ctrl = modifiers.contains(KeyModifiers::CONTROL);
    let alt = modifiers.contains(KeyModifiers::ALT);
    let shift = modifiers.contains(KeyModifiers::SHIFT);
    let decoded = match key.code {
        KeyCode::Char(character) => {
            if ctrl {
                Key::Ctrl(character.to_ascii_lowercase())
            } else if alt {
                Key::Alt(character)
            } else {
                Key::Char(character)
            }
        }
        KeyCode::Enter => {
            if alt {
                Key::AltEnter
            } else {
                Key::Enter
            }
        }
        KeyCode::Esc => Key::Esc,
        KeyCode::Backspace => {
            if ctrl {
                Key::CtrlBackspace
            } else {
                Key::Backspace
            }
        }
        KeyCode::Delete => Key::Delete,
        KeyCode::Tab => {
            if shift {
                Key::BackTab
            } else {
                Key::Tab
            }
        }
        KeyCode::BackTab => Key::BackTab,
        KeyCode::Up => navigation(ctrl, shift, Key::Up, Key::CtrlUp, Key::ShiftUp),
        KeyCode::Down => navigation(ctrl, shift, Key::Down, Key::CtrlDown, Key::ShiftDown),
        KeyCode::Left => {
            if ctrl {
                Key::CtrlLeft
            } else if alt {
                Key::AltLeft
            } else {
                Key::Left
            }
        }
        KeyCode::Right => {
            if ctrl {
                Key::CtrlRight
            } else if alt {
                Key::AltRight
            } else {
                Key::Right
            }
        }
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::PageUp => {
            if ctrl {
                Key::CtrlPageUp
            } else {
                Key::PageUp
            }
        }
        KeyCode::PageDown => {
            if ctrl {
                Key::CtrlPageDown
            } else {
                Key::PageDown
            }
        }
        KeyCode::F(number) => Key::Function(number),
        _ => return None,
    };
    Some(decoded)
}

fn navigation(ctrl: bool, shift: bool, plain: Key, ctrl_key: Key, shift_key: Key) -> Key {
    if ctrl {
        ctrl_key
    } else if shift {
        shift_key
    } else {
        plain
    }
}