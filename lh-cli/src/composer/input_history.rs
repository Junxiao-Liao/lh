use super::Editor;

impl Editor {
    pub fn fill_history(&mut self, prompts: Vec<String>) {
        if self.history.is_empty() {
            self.history = prompts;
        }
    }

    pub fn history(&self) -> &[String] {
        &self.history
    }

    pub fn record_history(&mut self, text: &str) {
        if !text.is_empty() && self.history.last().map(String::as_str) != Some(text) {
            self.history.push(text.to_owned());
        }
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
}
