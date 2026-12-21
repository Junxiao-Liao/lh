use ratatui::text::Line;

use crate::ui::text::char_display_width;

#[derive(Clone, Debug)]
pub struct RenderedLine {
    pub line: Line<'static>,
    pub source: String,
    pub gutter_cols: usize,
    pub join_with_previous: Option<&'static str>,
    pub col_to_source_range: Vec<(usize, usize)>,
}

impl RenderedLine {
    pub fn empty() -> Self {
        Self {
            line: Line::default(),
            source: String::new(),
            gutter_cols: 0,
            join_with_previous: None,
            col_to_source_range: Vec::new(),
        }
    }

    pub fn plain(
        line: Line<'static>,
        source: String,
        gutter_cols: usize,
        join_with_previous: Option<&'static str>,
    ) -> Self {
        let col_to_source_range = build_linear_map(&source, gutter_cols);
        Self {
            line,
            source,
            gutter_cols,
            join_with_previous,
            col_to_source_range,
        }
    }

    pub fn mapped(
        line: Line<'static>,
        source: String,
        gutter_cols: usize,
        join_with_previous: Option<&'static str>,
        col_to_source_range: Vec<(usize, usize)>,
    ) -> Self {
        Self {
            line,
            source,
            gutter_cols,
            join_with_previous,
            col_to_source_range,
        }
    }

    pub fn visible_width(&self) -> usize {
        self.line
            .spans
            .iter()
            .flat_map(|span| span.content.chars())
            .map(char_display_width)
            .sum()
    }

    pub fn slice_source(&self, start_col: usize, end_col: usize) -> &str {
        if self.source.is_empty() || start_col >= end_col {
            return "";
        }
        let width = self.visible_width();
        if start_col < self.gutter_cols && end_col >= width {
            return &self.source;
        }
        let start_byte = self.range_start_at(start_col);
        let end_byte = self.range_end_at(end_col.saturating_sub(1));
        if start_byte >= end_byte || end_byte > self.source.len() {
            return "";
        }
        &self.source[start_byte..end_byte]
    }

    fn range_start_at(&self, col: usize) -> usize {
        if self.col_to_source_range.is_empty() {
            return 0;
        }
        if col < self.gutter_cols {
            return 0;
        }
        let Some(&(start, _)) = self.col_to_source_range.get(col) else {
            return self.source.len();
        };
        start.min(self.source.len())
    }

    fn range_end_at(&self, col: usize) -> usize {
        if self.col_to_source_range.is_empty() {
            return self.source.len();
        }
        if col < self.gutter_cols {
            return 0;
        }
        let Some(&(_, end)) = self.col_to_source_range.get(col) else {
            return self.source.len();
        };
        end.min(self.source.len())
    }
}

fn build_linear_map(source: &str, gutter_cols: usize) -> Vec<(usize, usize)> {
    let mut map = vec![(0usize, 0usize); gutter_cols];
    let mut last_content: Option<usize> = None;
    for (byte_index, ch) in source.char_indices() {
        let width = char_display_width(ch);
        let byte_end = byte_index + ch.len_utf8();
        if width == 0 {
            if let Some(index) = last_content {
                map[index].1 = byte_end;
            }
            continue;
        }
        for _ in 0..width {
            map.push((byte_index, byte_end));
        }
        last_content = Some(map.len() - 1);
    }
    map
}
