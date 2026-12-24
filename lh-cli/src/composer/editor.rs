use super::{
    editor_motion::{word_boundary_left, word_boundary_right},
    paste_chips::PasteChips,
};

#[derive(Clone, Debug)]
struct Snapshot {
    lines: Vec<String>,
    cursor: (usize, usize),
}

#[derive(Clone, Debug)]
pub struct Editor {
    lines: Vec<String>,
    cursor: (usize, usize),
    history: Vec<String>,
    history_index: Option<usize>,
    draft: Option<String>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    chips: PasteChips,
}

impl Default for Editor {
    fn default() -> Self {
        Self::new()
    }
}

impl Editor {
    pub fn new() -> Self {
        Self {
            lines: vec![String::new()],
            cursor: (0, 0),
            history: Vec::new(),
            history_index: None,
            draft: None,
            undo: Vec::new(),
            redo: Vec::new(),
            chips: PasteChips::new(),
        }
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn cursor(&self) -> (usize, usize) {
        self.cursor
    }

    pub fn set_cursor(&mut self, line: usize, offset: usize) {
        let clamped_line = line.min(self.lines.len().saturating_sub(1));
        let max_offset = self
            .lines
            .get(clamped_line)
            .map_or(0, |text| text.chars().count());
        self.cursor = (clamped_line, offset.min(max_offset));
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    pub fn expanded_text(&self) -> String {
        self.chips.expand(&self.text())
    }

    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(|line| line.is_empty())
    }

    pub fn set_text(&mut self, text: &str) {
        self.lines = if text.is_empty() {
            vec![String::new()]
        } else {
            text.split('\n').map(str::to_owned).collect()
        };
        self.cursor = (
            self.lines.len() - 1,
            self.lines.last().map_or(0, |l| l.chars().count()),
        );
    }

    pub fn clear(&mut self) {
        self.lines = vec![String::new()];
        self.cursor = (0, 0);
        self.history_index = None;
        self.draft = None;
        self.chips.clear();
    }

    pub fn clear_undoable(&mut self) {
        if self.is_empty() {
            return;
        }
        self.snapshot();
        self.lines = vec![String::new()];
        self.cursor = (0, 0);
        self.history_index = None;
        self.draft = None;
    }

    pub fn record_history(&mut self, text: &str) {
        if !text.is_empty() && self.history.last().map(String::as_str) != Some(text) {
            self.history.push(text.to_owned());
        }
    }

    pub fn submit(&mut self) -> String {
        let expanded = self.expanded_text();
        self.record_history(&expanded);
        self.clear();
        self.undo.clear();
        self.redo.clear();
        expanded
    }

    pub fn paste(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        if PasteChips::should_collapse(&normalized) {
            let token = self.chips.register(&normalized);
            self.insert(&token);
        } else {
            self.insert(&normalized);
        }
    }

    pub fn insert(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.snapshot();
        for character in text.chars() {
            if character == '\n' {
                self.newline_inner();
            } else if character != '\r' {
                self.insert_char_inner(character);
            }
        }
    }

    pub fn insert_char(&mut self, character: char) {
        self.snapshot();
        self.insert_char_inner(character);
    }

    pub fn newline(&mut self) {
        self.snapshot();
        self.newline_inner();
    }

    pub fn replace_line_range(
        &mut self,
        line_index: usize,
        start_char: usize,
        end_char: usize,
        replacement: &str,
    ) {
        let Some(line) = self.lines.get(line_index) else {
            return;
        };
        let chars: Vec<char> = line.chars().collect();
        let clamped_start = start_char.min(chars.len());
        let clamped_end = end_char.min(chars.len()).max(clamped_start);
        self.snapshot();
        let mut updated: String = chars
            .get(..clamped_start)
            .unwrap_or_default()
            .iter()
            .collect();
        updated.push_str(replacement);
        let new_offset = clamped_start + replacement.chars().count();
        updated.extend(chars.get(clamped_end..).unwrap_or_default().iter());
        if let Some(slot) = self.lines.get_mut(line_index) {
            *slot = updated;
        }
        self.cursor = (line_index, new_offset);
    }

    pub fn backspace(&mut self) {
        let (line, offset) = self.cursor;
        if offset == 0 && line == 0 {
            return;
        }
        self.snapshot();
        self.backspace_inner();
    }

    pub fn delete_forward(&mut self) {
        let (line, offset) = self.cursor;
        let Some(current) = self.lines.get(line) else {
            return;
        };
        let characters: Vec<char> = current.chars().collect();
        if offset == characters.len() && line + 1 >= self.lines.len() {
            return;
        }
        self.snapshot();
        if offset < characters.len() {
            let mut removed = characters;
            removed.remove(offset);
            if let Some(slot) = self.lines.get_mut(line) {
                *slot = removed.into_iter().collect();
            }
        } else if line + 1 < self.lines.len() {
            let next = self.lines.remove(line + 1);
            if let Some(slot) = self.lines.get_mut(line) {
                slot.push_str(&next);
            }
        }
    }

    pub fn delete_word_backward(&mut self) {
        let (line, offset) = self.cursor;
        if offset == 0 && line == 0 {
            return;
        }
        self.snapshot();
        if offset == 0 {
            self.backspace_inner();
            return;
        }
        let Some(current) = self.lines.get(line) else {
            return;
        };
        let characters: Vec<char> = current.chars().collect();
        let clamped_offset = offset.min(characters.len());
        let start = word_boundary_left(&characters, clamped_offset);
        let kept: String = characters
            .get(..start)
            .unwrap_or_default()
            .iter()
            .chain(characters.get(clamped_offset..).unwrap_or_default().iter())
            .collect();
        if let Some(slot) = self.lines.get_mut(line) {
            *slot = kept;
        }
        self.cursor.1 = start;
    }

    pub fn delete_word_forward(&mut self) {
        let (line, offset) = self.cursor;
        let Some(current) = self.lines.get(line) else {
            return;
        };
        let characters: Vec<char> = current.chars().collect();
        if offset >= characters.len() {
            if line + 1 < self.lines.len() {
                self.snapshot();
                let next = self.lines.remove(line + 1);
                if let Some(slot) = self.lines.get_mut(line) {
                    slot.push_str(&next);
                }
            }
            return;
        }
        self.snapshot();
        let end = word_boundary_right(&characters, offset);
        let kept: String = characters
            .get(..offset)
            .unwrap_or_default()
            .iter()
            .chain(characters.get(end..).unwrap_or_default().iter())
            .collect();
        if let Some(slot) = self.lines.get_mut(line) {
            *slot = kept;
        }
    }

    pub fn move_left(&mut self) {
        let (line, offset) = self.cursor;
        if offset > 0 {
            self.cursor.1 -= 1;
        } else if line > 0 {
            let prev_len = self
                .lines
                .get(line - 1)
                .map_or(0, |text| text.chars().count());
            self.cursor = (line - 1, prev_len);
        }
    }

    pub fn move_right(&mut self) {
        let (line, offset) = self.cursor;
        let line_len = self.lines.get(line).map_or(0, |text| text.chars().count());
        if offset < line_len {
            self.cursor.1 += 1;
        } else if line + 1 < self.lines.len() {
            self.cursor = (line + 1, 0);
        }
    }

    pub fn move_up(&mut self) {
        let (line, offset) = self.cursor;
        if line > 0 {
            let prev_len = self
                .lines
                .get(line - 1)
                .map_or(0, |text| text.chars().count());
            self.cursor = (line - 1, offset.min(prev_len));
        }
    }

    pub fn move_down(&mut self) {
        let (line, offset) = self.cursor;
        if line + 1 < self.lines.len() {
            let next_len = self
                .lines
                .get(line + 1)
                .map_or(0, |text| text.chars().count());
            self.cursor = (line + 1, offset.min(next_len));
        }
    }

    pub fn move_word_left(&mut self) {
        let (line, offset) = self.cursor;
        if offset == 0 {
            self.move_left();
            return;
        }
        let Some(current) = self.lines.get(line) else {
            return;
        };
        let characters: Vec<char> = current.chars().collect();
        self.cursor.1 = word_boundary_left(&characters, offset.min(characters.len()));
    }

    pub fn move_word_right(&mut self) {
        let (line, offset) = self.cursor;
        let Some(current) = self.lines.get(line) else {
            return;
        };
        let characters: Vec<char> = current.chars().collect();
        if offset >= characters.len() {
            self.move_right();
            return;
        }
        self.cursor.1 = word_boundary_right(&characters, offset);
    }

    pub fn move_home(&mut self) {
        self.cursor.1 = 0;
    }

    pub fn move_end(&mut self) {
        self.cursor.1 = self
            .lines
            .get(self.cursor.0)
            .map_or(0, |text| text.chars().count());
    }

    pub fn move_buffer_start(&mut self) {
        self.cursor = (0, 0);
    }

    pub fn move_buffer_end(&mut self) {
        let last = self.lines.len().saturating_sub(1);
        let last_len = self.lines.get(last).map_or(0, |text| text.chars().count());
        self.cursor = (last, last_len);
    }

    pub fn at_first_line(&self) -> bool {
        self.cursor.0 == 0
    }

    pub fn at_last_line(&self) -> bool {
        self.cursor.0 == self.lines.len() - 1
    }

    pub fn is_single_line(&self) -> bool {
        self.lines.len() == 1
    }

    pub fn history_previous(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let index = match self.history_index {
            None => {
                self.draft = Some(self.text());
                self.history.len() - 1
            }
            Some(0) => 0,
            Some(index) => index - 1,
        };
        self.history_index = Some(index);
        if let Some(text) = self.history.get(index).cloned() {
            self.set_text(&text);
        }
    }

    pub fn history_next(&mut self) {
        let Some(index) = self.history_index else {
            return;
        };
        if let Some(text) = self.history.get(index + 1).cloned() {
            self.history_index = Some(index + 1);
            self.set_text(&text);
        } else {
            self.history_index = None;
            let draft = self.draft.take().unwrap_or_default();
            self.set_text(&draft);
        }
    }

    pub fn undo(&mut self) {
        if let Some(snapshot) = self.undo.pop() {
            self.redo.push(self.snapshot_value());
            self.restore(snapshot);
        }
    }

    pub fn redo(&mut self) {
        if let Some(snapshot) = self.redo.pop() {
            self.undo.push(self.snapshot_value());
            self.restore(snapshot);
        }
    }

    fn insert_char_inner(&mut self, character: char) {
        let (line, offset) = self.cursor;
        let Some(slot) = self.lines.get_mut(line) else {
            return;
        };
        let mut characters: Vec<char> = slot.chars().collect();
        let insert_at = offset.min(characters.len());
        characters.insert(insert_at, character);
        *slot = characters.into_iter().collect();
        self.cursor.1 = insert_at + 1;
    }

    fn newline_inner(&mut self) {
        let (line, offset) = self.cursor;
        let Some(current) = self.lines.get(line) else {
            return;
        };
        let characters: Vec<char> = current.chars().collect();
        let split_at = offset.min(characters.len());
        let before: String = characters
            .get(..split_at)
            .unwrap_or_default()
            .iter()
            .collect();
        let after: String = characters
            .get(split_at..)
            .unwrap_or_default()
            .iter()
            .collect();
        if let Some(slot) = self.lines.get_mut(line) {
            *slot = before;
        }
        self.lines.insert(line + 1, after);
        self.cursor = (line + 1, 0);
    }

    fn backspace_inner(&mut self) {
        let (line, offset) = self.cursor;
        if offset > 0 {
            if let Some(slot) = self.lines.get_mut(line) {
                let mut characters: Vec<char> = slot.chars().collect();
                if offset <= characters.len() {
                    characters.remove(offset - 1);
                    *slot = characters.into_iter().collect();
                }
            }
            self.cursor.1 -= 1;
        } else if line > 0 && line < self.lines.len() {
            let current = self.lines.remove(line);
            if let Some(prev) = self.lines.get_mut(line - 1) {
                let previous_len = prev.chars().count();
                prev.push_str(&current);
                self.cursor = (line - 1, previous_len);
            }
        }
    }

    fn snapshot(&mut self) {
        self.undo.push(self.snapshot_value());
        self.redo.clear();
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
    }

    fn snapshot_value(&self) -> Snapshot {
        Snapshot {
            lines: self.lines.clone(),
            cursor: self.cursor,
        }
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.lines = snapshot.lines;
        self.cursor = snapshot.cursor;
    }
}
