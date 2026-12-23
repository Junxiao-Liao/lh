const MAX_INLINE_LINES: usize = 10;
const MAX_INLINE_CHARS: usize = 1000;

#[derive(Clone, Debug, Default)]
pub(super) struct PasteChips {
    next_id: usize,
    entries: Vec<(String, String)>,
}

impl PasteChips {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn should_collapse(text: &str) -> bool {
        let line_count = text.lines().count();
        line_count > MAX_INLINE_LINES || text.chars().count() > MAX_INLINE_CHARS
    }

    pub(super) fn register(&mut self, text: &str) -> String {
        self.next_id += 1;
        let line_count = text.lines().count();
        let token = if line_count > 1 {
            rust_i18n::t!(
                crate::strings::PASTED_LINES,
                id = self.next_id.to_string(),
                count = line_count.to_string()
            )
            .to_string()
        } else {
            rust_i18n::t!(
                crate::strings::PASTED_CHARS,
                id = self.next_id.to_string(),
                count = text.chars().count().to_string()
            )
            .to_string()
        };
        self.entries.push((token.clone(), text.to_owned()));
        token
    }

    pub(super) fn expand(&self, text: &str) -> String {
        let mut expanded = text.to_owned();
        for (token, content) in &self.entries {
            expanded = expanded.replace(token, content);
        }
        expanded
    }

    pub(super) fn clear(&mut self) {
        self.next_id = 0;
        self.entries.clear();
    }
}
