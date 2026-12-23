use super::paste_chips::PasteChips;
use crate::{keymap::Action, terminal::Key};

pub fn apply_editing_key(editor: &mut Editor, key: Key, action: Option<Action>) -> bool {
    match (key, action) {
        (Key::Left, _) | (_, Some(Action::CursorLeft)) => editor.move_left(),
        (Key::Right, _) | (_, Some(Action::CursorRight)) => editor.move_right(),
        (Key::Home, _) | (_, Some(Action::CursorHome)) => editor.move_home(),
        (Key::End, _) | (_, Some(Action::CursorEnd)) => editor.move_end(),
        (Key::Delete, _) | (_, Some(Action::DeleteForward)) => editor.delete_forward(),
        (_, Some(Action::CursorWordLeft)) => editor.move_word_left(),
        (_, Some(Action::CursorWordRight)) => editor.move_word_right(),
        (_, Some(Action::CursorBufferStart)) => editor.move_buffer_start(),
        (_, Some(Action::CursorBufferEnd)) => editor.move_buffer_end(),
        (Key::CtrlBackspace | Key::AltBackspace | Key::Ctrl('w') | Key::Ctrl('h'), _)
        | (_, Some(Action::DeleteWordBackward)) => editor.delete_word_backward(),
        (Key::CtrlDelete | Key::AltDelete | Key::Alt('d') | Key::Alt('D'), _)
        | (_, Some(Action::DeleteWordForward)) => editor.delete_word_forward(),
        (_, Some(Action::Undo)) => editor.undo(),
        (_, Some(Action::Redo)) => editor.redo(),
        _ => return false,
    }
    true
}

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
        let max_offset = self.lines[clamped_line].chars().count();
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
            self.lines.last().map(|l| l.chars().count()).unwrap_or(0),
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
        let mut updated: String = chars[..clamped_start].iter().collect();
        updated.push_str(replacement);
        let new_offset = clamped_start + replacement.chars().count();
        updated.extend(chars[clamped_end..].iter());
        self.lines[line_index] = updated;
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
        let characters: Vec<char> = self.lines[line].chars().collect();
        if offset == characters.len() && line + 1 >= self.lines.len() {
            return;
        }
        self.snapshot();
        if offset < characters.len() {
            let mut removed = characters;
            removed.remove(offset);
            self.lines[line] = removed.into_iter().collect();
        } else if line + 1 < self.lines.len() {
            let next = self.lines.remove(line + 1);
            self.lines[line].push_str(&next);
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
        let characters: Vec<char> = self.lines[line].chars().collect();
        let start = word_boundary_left(&characters, offset);
        let kept: String = characters[..start]
            .iter()
            .chain(characters[offset..].iter())
            .collect();
        self.lines[line] = kept;
        self.cursor.1 = start;
    }

    pub fn delete_word_forward(&mut self) {
        let (line, offset) = self.cursor;
        let characters: Vec<char> = self.lines[line].chars().collect();
        if offset >= characters.len() {
            if line + 1 < self.lines.len() {
                self.snapshot();
                let next = self.lines.remove(line + 1);
                self.lines[line].push_str(&next);
            }
            return;
        }
        self.snapshot();
        let end = word_boundary_right(&characters, offset);
        let kept: String = characters[..offset]
            .iter()
            .chain(characters[end..].iter())
            .collect();
        self.lines[line] = kept;
    }

    pub fn move_left(&mut self) {
        let (line, offset) = self.cursor;
        if offset > 0 {
            self.cursor.1 -= 1;
        } else if line > 0 {
            self.cursor = (line - 1, self.lines[line - 1].chars().count());
        }
    }

    pub fn move_right(&mut self) {
        let (line, offset) = self.cursor;
        if offset < self.lines[line].chars().count() {
            self.cursor.1 += 1;
        } else if line + 1 < self.lines.len() {
            self.cursor = (line + 1, 0);
        }
    }

    pub fn move_up(&mut self) {
        let (line, offset) = self.cursor;
        if line > 0 {
            self.cursor = (line - 1, offset.min(self.lines[line - 1].chars().count()));
        }
    }

    pub fn move_down(&mut self) {
        let (line, offset) = self.cursor;
        if line + 1 < self.lines.len() {
            self.cursor = (line + 1, offset.min(self.lines[line + 1].chars().count()));
        }
    }

    pub fn move_word_left(&mut self) {
        let (line, offset) = self.cursor;
        if offset == 0 {
            self.move_left();
            return;
        }
        let characters: Vec<char> = self.lines[line].chars().collect();
        self.cursor.1 = word_boundary_left(&characters, offset);
    }

    pub fn move_word_right(&mut self) {
        let (line, offset) = self.cursor;
        let characters: Vec<char> = self.lines[line].chars().collect();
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
        self.cursor.1 = self.lines[self.cursor.0].chars().count();
    }

    pub fn move_buffer_start(&mut self) {
        self.cursor = (0, 0);
    }

    pub fn move_buffer_end(&mut self) {
        let last = self.lines.len().saturating_sub(1);
        self.cursor = (last, self.lines[last].chars().count());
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
        let text = self.history[index].clone();
        self.set_text(&text);
    }

    pub fn history_next(&mut self) {
        let Some(index) = self.history_index else {
            return;
        };
        if index + 1 < self.history.len() {
            self.history_index = Some(index + 1);
            let text = self.history[index + 1].clone();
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
        let mut characters: Vec<char> = self.lines[line].chars().collect();
        characters.insert(offset, character);
        self.lines[line] = characters.into_iter().collect();
        self.cursor.1 += 1;
    }

    fn newline_inner(&mut self) {
        let (line, offset) = self.cursor;
        let characters: Vec<char> = self.lines[line].chars().collect();
        let before: String = characters[..offset].iter().collect();
        let after: String = characters[offset..].iter().collect();
        self.lines[line] = before;
        self.lines.insert(line + 1, after);
        self.cursor = (line + 1, 0);
    }

    fn backspace_inner(&mut self) {
        let (line, offset) = self.cursor;
        if offset > 0 {
            let characters: Vec<char> = self.lines[line].chars().collect();
            let mut removed = characters;
            removed.remove(offset - 1);
            self.lines[line] = removed.into_iter().collect();
            self.cursor.1 -= 1;
        } else if line > 0 {
            let current = self.lines.remove(line);
            let previous_len = self.lines[line - 1].chars().count();
            self.lines[line - 1].push_str(&current);
            self.cursor = (line - 1, previous_len);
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

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn word_boundary_left(characters: &[char], offset: usize) -> usize {
    let mut pos = offset;
    while pos > 0 && characters[pos - 1].is_whitespace() {
        pos -= 1;
    }
    if pos == 0 {
        return 0;
    }
    let want_word = is_word_char(characters[pos - 1]);
    while pos > 0
        && !characters[pos - 1].is_whitespace()
        && is_word_char(characters[pos - 1]) == want_word
    {
        pos -= 1;
    }
    pos
}

fn word_boundary_right(characters: &[char], offset: usize) -> usize {
    let mut pos = offset;
    if pos < characters.len() && !characters[pos].is_whitespace() {
        let want_word = is_word_char(characters[pos]);
        while pos < characters.len()
            && !characters[pos].is_whitespace()
            && is_word_char(characters[pos]) == want_word
        {
            pos += 1;
        }
    }
    while pos < characters.len() && characters[pos].is_whitespace() {
        pos += 1;
    }
    pos
}
