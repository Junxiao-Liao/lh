//! The decoded terminal input vocabulary. Pure data: the decoder maps
//! crossterm events onto these keys and the keymap matches bindings against
//! them, so neither depends on the terminal library's types.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Char(char),
    Ctrl(char),
    Alt(char),
    Enter,
    AltEnter,
    Esc,
    Backspace,
    CtrlBackspace,
    Delete,
    Tab,
    BackTab,
    Up,
    Down,
    Left,
    Right,
    ShiftUp,
    ShiftDown,
    CtrlUp,
    CtrlDown,
    CtrlLeft,
    CtrlRight,
    AltLeft,
    AltRight,
    Home,
    End,
    PageUp,
    PageDown,
    CtrlPageUp,
    CtrlPageDown,
    Function(u8),
}

/// A decoded input event. Paste, resize and focus are not keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    Key(Key),
    Paste(String),
    Resize(u16, u16),
    Focus(bool),
}