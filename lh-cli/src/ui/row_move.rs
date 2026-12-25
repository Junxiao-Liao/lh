use crate::terminal::Key;

const PAGE_ROWS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowMove {
    Up,
    Down,
    PageUp,
    PageDown,
    First,
    Last,
}

impl RowMove {
    pub fn from_key(key: Key) -> Option<Self> {
        match key {
            Key::Up => Some(Self::Up),
            Key::Down => Some(Self::Down),
            Key::PageUp => Some(Self::PageUp),
            Key::PageDown => Some(Self::PageDown),
            Key::Home => Some(Self::First),
            Key::End => Some(Self::Last),
            _ => None,
        }
    }

    pub fn applied(self, row: usize, count: usize) -> usize {
        let last = count.saturating_sub(1);
        match self {
            Self::Up => row.checked_sub(1).unwrap_or(last),
            Self::Down if row >= last => 0,
            Self::Down => row + 1,
            Self::PageUp => row.saturating_sub(PAGE_ROWS),
            Self::PageDown => (row + PAGE_ROWS).min(last),
            Self::First => 0,
            Self::Last => last,
        }
    }
}
