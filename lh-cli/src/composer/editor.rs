//! The multiline composer editor: a char-addressed text buffer with cursor
//! movement, history, undo and paste. Pure state; the app maps keys onto these
//! operations and the renderer draws the buffer.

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
        }
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn cursor(&self) -> (usize, usize) {
        self.cursor
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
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
        self.cursor = (self.lines.len() - 1, self.lines.last().map(|l| l.chars().count()).unwrap_or(0));
    }

    pub fn clear(&mut self) {
        self.lines = vec![String::new()];
        self.cursor = (0, 0);
        self.history_index = None;
        self.draft = None;
    }

    /// Submits the current text into history and clears the buffer.
    pub fn submit(&mut self) -> String {
        let text = self.text();
        if !text.is_empty() {
            self.history.push(text.clone());
        }
        self.clear();
        self.undo.clear();
        self.redo.clear();
        text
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

    pub fn backspace(&mut self) {
        self.snapshot();
        let (line, offset) = self.cursor;
        if offset > 0 {
            let characters: Vec<char> = self.lines[line].chars().collect();
            let mut removed = characters.clone();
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

    pub fn delete_forward(&mut self) {
        self.snapshot();
        let (line, offset) = self.cursor;
        let characters: Vec<char> = self.lines[line].chars().collect();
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
        self.snapshot();
        let (line, offset) = self.cursor;
        if offset == 0 {
            self.backspace_inner();
            return;
        }
        let characters: Vec<char> = self.lines[line].chars().collect();
        let mut start = offset;
        while start > 0 && characters[start - 1] == ' ' {
            start -= 1;
        }
        while start > 0 && characters[start - 1] != ' ' {
            start -= 1;
        }
        let kept: String = characters[..start].iter().chain(characters[offset..].iter()).collect();
        self.lines[line] = kept;
        self.cursor.1 = start;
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
        let mut start = offset;
        while start > 0 && characters[start - 1] == ' ' {
            start -= 1;
        }
        while start > 0 && characters[start - 1] != ' ' {
            start -= 1;
        }
        self.cursor.1 = start;
    }

    pub fn move_word_right(&mut self) {
        let (line, offset) = self.cursor;
        let characters: Vec<char> = self.lines[line].chars().collect();
        if offset >= characters.len() {
            self.move_right();
            return;
        }
        let mut end = offset;
        while end < characters.len() && characters[end] != ' ' {
            end += 1;
        }
        while end < characters.len() && characters[end] == ' ' {
            end += 1;
        }
        self.cursor.1 = end;
    }

    pub fn move_home(&mut self) {
        self.cursor.1 = 0;
    }

    pub fn move_end(&mut self) {
        self.cursor.1 = self.lines[self.cursor.0].chars().count();
    }

    pub fn at_first_line(&self) -> bool {
        self.cursor.0 == 0
    }

    pub fn at_last_line(&self) -> bool {
        self.cursor.0 == self.lines.len() - 1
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