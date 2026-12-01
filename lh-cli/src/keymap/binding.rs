use crate::terminal::Key;

pub fn parse(text: &str) -> Option<Key> {
    let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
    if parts.iter().any(|part| part.is_empty()) {
        return None;
    }
    let key_name = parts.pop()?;
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    for modifier in parts {
        match modifier.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" | "meta" => alt = true,
            "shift" => shift = true,
            _ => return None,
        }
    }
    let base = base_key(key_name)?;
    Some(apply_modifiers(base, ctrl, alt, shift))
}

fn base_key(name: &str) -> Option<Key> {
    let lower = name.to_ascii_lowercase();
    let key = match lower.as_str() {
        "enter" | "return" => Key::Enter,
        "esc" | "escape" => Key::Esc,
        "tab" => Key::Tab,
        "backtab" => Key::BackTab,
        "backspace" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "space" => Key::Char(' '),
        _ => {
            if let Some(number) = lower.strip_prefix('f') {
                let number: u8 = number.parse().ok()?;
                if (1..=12).contains(&number) {
                    return Some(Key::Function(number));
                }
                return None;
            }
            let mut characters = name.chars();
            let character = characters.next()?;
            if characters.next().is_some() {
                return None;
            }
            Key::Char(character)
        }
    };
    Some(key)
}

fn apply_modifiers(base: Key, ctrl: bool, alt: bool, shift: bool) -> Key {
    match base {
        Key::Char(character) => {
            if ctrl {
                Key::Ctrl(character.to_ascii_lowercase())
            } else if alt {
                Key::Alt(character)
            } else {
                Key::Char(character)
            }
        }
        Key::Enter if ctrl => Key::CtrlEnter,
        Key::Enter if alt => Key::AltEnter,
        Key::Enter if shift => Key::ShiftEnter,
        Key::Tab if shift => Key::BackTab,
        Key::Backspace if ctrl => Key::CtrlBackspace,
        Key::Backspace if alt => Key::AltBackspace,
        Key::Up if ctrl => Key::CtrlUp,
        Key::Up if shift => Key::ShiftUp,
        Key::Down if ctrl => Key::CtrlDown,
        Key::Down if shift => Key::ShiftDown,
        Key::Left if ctrl => Key::CtrlLeft,
        Key::Left if alt => Key::AltLeft,
        Key::Right if ctrl => Key::CtrlRight,
        Key::Right if alt => Key::AltRight,
        Key::PageUp if ctrl => Key::CtrlPageUp,
        Key::PageDown if ctrl => Key::CtrlPageDown,
        other => other,
    }
}

pub fn format(key: Key) -> String {
    match key {
        Key::Char(' ') => "space".to_owned(),
        Key::Char(character) => character.to_string(),
        Key::Ctrl(character) => format!("ctrl+{character}"),
        Key::Alt(character) => format!("alt+{character}"),
        Key::Enter => "enter".to_owned(),
        Key::CtrlEnter => "ctrl+enter".to_owned(),
        Key::ShiftEnter => "shift+enter".to_owned(),
        Key::AltEnter => "alt+enter".to_owned(),
        Key::Esc => "esc".to_owned(),
        Key::Backspace => "backspace".to_owned(),
        Key::CtrlBackspace => "ctrl+backspace".to_owned(),
        Key::AltBackspace => "alt+backspace".to_owned(),
        Key::Delete => "delete".to_owned(),
        Key::Tab => "tab".to_owned(),
        Key::BackTab => "shift+tab".to_owned(),
        Key::Up => "up".to_owned(),
        Key::Down => "down".to_owned(),
        Key::Left => "left".to_owned(),
        Key::Right => "right".to_owned(),
        Key::ShiftUp => "shift+up".to_owned(),
        Key::ShiftDown => "shift+down".to_owned(),
        Key::CtrlUp => "ctrl+up".to_owned(),
        Key::CtrlDown => "ctrl+down".to_owned(),
        Key::CtrlLeft => "ctrl+left".to_owned(),
        Key::CtrlRight => "ctrl+right".to_owned(),
        Key::AltLeft => "alt+left".to_owned(),
        Key::AltRight => "alt+right".to_owned(),
        Key::Home => "home".to_owned(),
        Key::End => "end".to_owned(),
        Key::PageUp => "pageup".to_owned(),
        Key::PageDown => "pagedown".to_owned(),
        Key::CtrlPageUp => "ctrl+pageup".to_owned(),
        Key::CtrlPageDown => "ctrl+pagedown".to_owned(),
        Key::Function(number) => format!("f{number}"),
    }
}
