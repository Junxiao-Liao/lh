const MAX_INLINE_LINES: usize = 10;
const MAX_INLINE_CHARS: usize = 1000;

#[derive(Clone, Debug, Default)]
pub struct PasteChips {
    next_id: usize,
    entries: Vec<(String, String)>,
}

impl PasteChips {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn should_collapse(text: &str) -> bool {
        let line_count = text.lines().count();
        line_count > MAX_INLINE_LINES || text.chars().count() > MAX_INLINE_CHARS
    }

    pub fn register(&mut self, text: &str) -> String {
        self.next_id += 1;
        let line_count = text.lines().count();
        let token = if line_count > 1 {
            format!("[Pasted #{} · {} lines]", self.next_id, line_count)
        } else {
            format!(
                "[Pasted #{} · {} chars]",
                self.next_id,
                text.chars().count()
            )
        };
        self.entries.push((token.clone(), text.to_owned()));
        token
    }

    pub fn expand(&self, text: &str) -> String {
        let mut expanded = text.to_owned();
        for (token, content) in &self.entries {
            expanded = expanded.replace(token, content);
        }
        expanded
    }

    pub fn clear(&mut self) {
        self.next_id = 0;
        self.entries.clear();
    }
}
