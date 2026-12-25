use crate::terminal::Key;

const PAGE_LINES: usize = 10;

#[derive(Clone, Copy, Debug, Default)]
pub struct TextScroll {
    offset: usize,
    end: usize,
    follows_end: bool,
}

impl TextScroll {
    pub fn at_end() -> Self {
        Self {
            follows_end: true,
            ..Self::default()
        }
    }

    pub fn offset(self) -> usize {
        if self.follows_end {
            usize::MAX
        } else {
            self.offset
        }
    }

    pub fn handle_key(&mut self, key: Key) {
        let offset = match key {
            Key::Up => self.offset.saturating_sub(1),
            Key::Down => self.offset + 1,
            Key::PageUp => self.offset.saturating_sub(PAGE_LINES),
            Key::PageDown => self.offset + PAGE_LINES,
            Key::Home => 0,
            Key::End => self.end,
            _ => return,
        };
        self.scroll_to(offset);
    }

    pub fn scroll_to(&mut self, offset: usize) {
        if self.end > 0 {
            self.offset = offset.min(self.end);
            self.follows_end = offset >= self.end;
        }
    }

    pub fn set_end(&mut self, end: usize) {
        self.end = end;
        self.offset = if self.follows_end {
            end
        } else {
            self.offset.min(end)
        };
    }
}
