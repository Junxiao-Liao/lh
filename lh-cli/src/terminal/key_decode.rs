use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

use super::key::{Input, Key, MouseAction, MouseInput};

pub fn decode(event: Event) -> Option<Input> {
    match event {
        Event::Key(key) => decode_key(key).map(Input::Key),
        Event::Paste(text) => Some(Input::Paste(text)),
        Event::Resize(width, height) => Some(Input::Resize(width, height)),
        Event::Mouse(mouse) => decode_mouse(mouse).map(Input::Mouse),
        Event::FocusGained | Event::FocusLost => None,
    }
}

fn decode_mouse(mouse: MouseEvent) -> Option<MouseInput> {
    let action = match mouse.kind {
        MouseEventKind::Down(MouseButton::Left) => MouseAction::Down,
        MouseEventKind::Drag(MouseButton::Left) => MouseAction::Drag,
        MouseEventKind::Up(MouseButton::Left) => MouseAction::Up,
        MouseEventKind::Moved => MouseAction::Move,
        MouseEventKind::ScrollUp => MouseAction::ScrollUp,
        MouseEventKind::ScrollDown => MouseAction::ScrollDown,
        _ => return None,
    };
    Some(MouseInput {
        action,
        column: mouse.column,
        row: mouse.row,
    })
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
            if ctrl && shift {
                Key::CtrlShift(character.to_ascii_lowercase())
            } else if ctrl {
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
            } else if shift {
                Key::ShiftEnter
            } else {
                Key::Enter
            }
        }
        KeyCode::Esc => Key::Esc,
        KeyCode::Backspace => {
            if ctrl {
                Key::CtrlBackspace
            } else if alt {
                Key::AltBackspace
            } else {
                Key::Backspace
            }
        }
        KeyCode::Delete => {
            if ctrl {
                Key::CtrlDelete
            } else if alt {
                Key::AltDelete
            } else {
                Key::Delete
            }
        }
        KeyCode::Tab => {
            if shift {
                Key::BackTab
            } else {
                Key::Tab
            }
        }
        KeyCode::BackTab => Key::BackTab,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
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
        KeyCode::Home => {
            if ctrl {
                Key::CtrlHome
            } else {
                Key::Home
            }
        }
        KeyCode::End => {
            if ctrl {
                Key::CtrlEnd
            } else {
                Key::End
            }
        }
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::F(number) => Key::Function(number),
        _ => return None,
    };
    Some(decoded)
}
