use ratatui::text::Line;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Debug)]
pub struct RenderedLine {
    pub line: Line<'static>,
    pub source: String,
    pub gutter_cols: usize,
    pub join_with_previous: Option<&'static str>,
    pub col_to_source_byte: Vec<usize>,
}

impl RenderedLine {
    pub fn empty() -> Self {
        Self {
            line: Line::default(),
            source: String::new(),
            gutter_cols: 0,
            join_with_previous: None,
            col_to_source_byte: Vec::new(),
        }
    }

    pub fn plain(
        line: Line<'static>,
        source: String,
        gutter_cols: usize,
        join_with_previous: Option<&'static str>,
    ) -> Self {
        let col_to_source_byte = build_linear_map(&source, gutter_cols);
        Self {
            line,
            source,
            gutter_cols,
            join_with_previous,
            col_to_source_byte,
        }
    }

    pub fn mapped(
        line: Line<'static>,
        source: String,
        gutter_cols: usize,
        join_with_previous: Option<&'static str>,
        col_to_source_byte: Vec<usize>,
    ) -> Self {
        Self {
            line,
            source,
            gutter_cols,
            join_with_previous,
            col_to_source_byte,
        }
    }

    pub fn visible_width(&self) -> usize {
        self.line
            .spans
            .iter()
            .map(|span| span.content.as_ref().width())
            .sum()
    }

    pub fn slice_source(&self, start_col: usize, end_col: usize) -> &str {
        if self.source.is_empty() || start_col >= end_col {
            return "";
        }
        let width = self.visible_width();
        if start_col <= self.gutter_cols && end_col >= width {
            return &self.source;
        }
        let start_byte = self.byte_at_col(start_col, false);
        let end_byte = self.byte_at_col(end_col, true);
        if start_byte >= end_byte || end_byte > self.source.len() {
            return "";
        }
        &self.source[start_byte..end_byte]
    }

    fn byte_at_col(&self, col: usize, is_end: bool) -> usize {
        if self.col_to_source_byte.is_empty() {
            return if is_end { self.source.len() } else { 0 };
        }
        if col <= self.gutter_cols {
            return 0;
        }
        let idx = col.min(self.col_to_source_byte.len());
        if idx >= self.col_to_source_byte.len() {
            self.source.len()
        } else {
            self.col_to_source_byte[idx].min(self.source.len())
        }
    }
}

fn build_linear_map(source: &str, gutter_cols: usize) -> Vec<usize> {
    let mut map = vec![0usize; gutter_cols];
    for (byte_index, ch) in source.char_indices() {
        let char_w = unicode_width::UnicodeWidthChar::width(ch)
            .unwrap_or(0)
            .max(1);
        for _ in 0..char_w {
            map.push(byte_index);
        }
    }
    map
}
