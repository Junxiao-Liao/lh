use super::{
    cursor::Cursor,
    editor_motion::{word_boundary_left, word_boundary_right},
    paste_pills::PastePills,
};

#[derive(Clone, Debug)]
struct Snapshot {
    lines: Vec<String>,
    cursor: (usize, usize),
    keyword_dismissed: bool,
}

#[derive(Clone, Debug)]
pub struct Editor {
    lines: Vec<String>,
    pub(super) cursor: Cursor,
    pub(super) history: Vec<String>,
    pub(super) history_index: Option<usize>,
    pub(super) draft: Option<String>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    pills: PastePills,
    whole_text_selected: bool,
    keyword_dismissed: bool,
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
            cursor: Cursor::default(),
            history: Vec::new(),
            history_index: None,
            draft: None,
            undo: Vec::new(),
            redo: Vec::new(),
            pills: PastePills::default(),
            whole_text_selected: false,
            keyword_dismissed: false,
        }
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn cursor(&self) -> (usize, usize) {
        self.cursor.position
    }

    pub fn set_cursor(&mut self, line: usize, offset: usize) {
        let clamped_line = line.min(self.lines.len().saturating_sub(1));
        let max_offset = self
            .lines
            .get(clamped_line)
            .map_or(0, |text| text.chars().count());
        self.place_cursor(clamped_line, offset.min(max_offset));
        self.whole_text_selected = false;
    }

    fn place_cursor(&mut self, line: usize, offset: usize) {
        self.cursor = (line, offset).into();
    }

    pub fn select_whole_text(&mut self) {
        self.move_buffer_end();
        self.whole_text_selected = !self.is_empty();
    }

    pub fn whole_text_is_selected(&self) -> bool {
        self.whole_text_selected
    }

    pub fn unselect_text(&mut self) {
        self.whole_text_selected = false;
    }

    pub fn remove_selected_text(&mut self) -> bool {
        let removes = std::mem::take(&mut self.whole_text_selected);
        if removes {
            self.clear_undoable();
        }
        removes
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    pub fn expanded_text(&self) -> String {
        self.pills.expand(&self.text())
    }

    pub fn keyword_is_dismissed(&self) -> bool {
        self.keyword_dismissed
    }

    pub fn dismiss_keyword(&mut self) {
        self.snapshot();
        self.keyword_dismissed = true;
    }

    pub fn forget_dismissed_keyword(&mut self) {
        self.keyword_dismissed = false;
    }

    pub(super) fn pills(&self) -> &PastePills {
        &self.pills
    }

    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(std::string::String::is_empty)
    }

    pub fn set_text(&mut self, text: &str) {
        self.lines = if text.is_empty() {
            vec![String::new()]
        } else {
            text.split('\n').map(str::to_owned).collect()
        };
        self.place_cursor(
            self.lines.len() - 1,
            self.lines.last().map_or(0, |l| l.chars().count()),
        );
        self.whole_text_selected = false;
        self.keyword_dismissed = false;
    }

    pub fn clear(&mut self) {
        self.whole_text_selected = false;
        self.keyword_dismissed = false;
        self.lines = vec![String::new()];
        self.place_cursor(0, 0);
        self.history_index = None;
        self.draft = None;
        self.pills.clear();
    }

    pub fn clear_undoable(&mut self) {
        if self.is_empty() {
            return;
        }
        self.snapshot();
        self.keyword_dismissed = false;
        self.lines = vec![String::new()];
        self.place_cursor(0, 0);
        self.history_index = None;
        self.draft = None;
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
        match self.pills.pill_for(&normalized) {
            Some(pill) => self.insert_char(pill),
            None => self.insert(&normalized),
        }
    }

    pub fn insert(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if !self.remove_selected_text() {
            self.snapshot();
        }
        for character in text.chars() {
            if character == '\n' {
                self.newline_inner();
            } else if character != '\r' {
                self.insert_char_inner(character);
            }
        }
    }

    pub fn insert_char(&mut self, character: char) {
        self.insert(character.encode_utf8(&mut [0; 4]));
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
        self.place_cursor(line_index, new_offset);
    }

    pub fn backspace(&mut self) {
        if self.remove_selected_text() {
            return;
        }
        let (line, offset) = self.cursor.position;
        if offset == 0 && line == 0 {
            return;
        }
        self.snapshot();
        self.backspace_inner();
    }

    pub fn delete_forward(&mut self) {
        let (line, offset) = self.cursor.position;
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
        let (line, offset) = self.cursor.position;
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
        self.place_cursor(line, start);
    }

    pub fn delete_word_forward(&mut self) {
        let (line, offset) = self.cursor.position;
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
        let (line, offset) = self.cursor.position;
        if offset > 0 {
            self.place_cursor(line, offset - 1);
        } else if line > 0 {
            let prev_len = self
                .lines
                .get(line - 1)
                .map_or(0, |text| text.chars().count());
            self.place_cursor(line - 1, prev_len);
        }
    }

    pub fn move_right(&mut self) {
        let (line, offset) = self.cursor.position;
        let line_len = self.lines.get(line).map_or(0, |text| text.chars().count());
        if offset < line_len {
            self.place_cursor(line, offset + 1);
        } else if line + 1 < self.lines.len() {
            self.place_cursor(line + 1, 0);
        }
    }

    pub fn move_word_left(&mut self) {
        let (line, offset) = self.cursor.position;
        if offset == 0 {
            self.move_left();
            return;
        }
        let Some(current) = self.lines.get(line) else {
            return;
        };
        let characters: Vec<char> = current.chars().collect();
        self.place_cursor(
            line,
            word_boundary_left(&characters, offset.min(characters.len())),
        );
    }

    pub fn move_word_right(&mut self) {
        let (line, offset) = self.cursor.position;
        let Some(current) = self.lines.get(line) else {
            return;
        };
        let characters: Vec<char> = current.chars().collect();
        if offset >= characters.len() {
            self.move_right();
            return;
        }
        self.place_cursor(line, word_boundary_right(&characters, offset));
    }

    pub fn move_home(&mut self) {
        self.place_cursor(self.cursor.position.0, 0);
    }

    pub fn move_end(&mut self) {
        let line = self.cursor.position.0;
        let length = self.lines.get(line).map_or(0, |text| text.chars().count());
        self.place_cursor(line, length);
    }

    pub fn move_buffer_start(&mut self) {
        self.place_cursor(0, 0);
    }

    pub fn move_buffer_end(&mut self) {
        let last = self.lines.len().saturating_sub(1);
        let last_len = self.lines.get(last).map_or(0, |text| text.chars().count());
        self.place_cursor(last, last_len);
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
        let (line, offset) = self.cursor.position;
        let Some(slot) = self.lines.get_mut(line) else {
            return;
        };
        let mut characters: Vec<char> = slot.chars().collect();
        let insert_at = offset.min(characters.len());
        characters.insert(insert_at, character);
        *slot = characters.into_iter().collect();
        self.place_cursor(line, insert_at + 1);
    }

    fn newline_inner(&mut self) {
        let (line, offset) = self.cursor.position;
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
        self.place_cursor(line + 1, 0);
    }

    fn backspace_inner(&mut self) {
        let (line, offset) = self.cursor.position;
        if offset > 0 {
            if let Some(slot) = self.lines.get_mut(line) {
                let mut characters: Vec<char> = slot.chars().collect();
                if offset <= characters.len() {
                    characters.remove(offset - 1);
                    *slot = characters.into_iter().collect();
                }
            }
            self.place_cursor(line, offset - 1);
        } else if line > 0 && line < self.lines.len() {
            let current = self.lines.remove(line);
            if let Some(prev) = self.lines.get_mut(line - 1) {
                let previous_len = prev.chars().count();
                prev.push_str(&current);
                self.place_cursor(line - 1, previous_len);
            }
        }
    }

    fn snapshot(&mut self) {
        self.cursor.wanted_column = None;
        self.undo.push(self.snapshot_value());
        self.redo.clear();
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
    }

    fn snapshot_value(&self) -> Snapshot {
        Snapshot {
            lines: self.lines.clone(),
            cursor: self.cursor.position,
            keyword_dismissed: self.keyword_dismissed,
        }
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.lines = snapshot.lines;
        self.cursor = snapshot.cursor.into();
        self.keyword_dismissed = snapshot.keyword_dismissed;
    }
}
