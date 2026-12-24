use ratatui::text::Line;
use unicode_segmentation::UnicodeSegmentation;

use crate::ui::text::{grapheme_display_width, spans_display_width};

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
        spans_display_width(&self.line.spans)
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
        self.source.get(start_byte..end_byte).unwrap_or("")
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
    let mut map = vec![(0, 0); gutter_cols];
    extend_source_map(&mut map, source, 0);
    map
}

pub(super) fn extend_source_map(map: &mut Vec<(usize, usize)>, text: &str, source_offset: usize) {
    let mut last_width = 0;
    for (offset, grapheme) in text.grapheme_indices(true) {
        let start = source_offset + offset;
        let end = start + grapheme.len();
        let width = grapheme_display_width(grapheme);
        if width == 0 {
            let start_index = map.len().saturating_sub(last_width);
            if let Some(slice) = map.get_mut(start_index..) {
                for (_, end_byte) in slice {
                    *end_byte = end;
                }
            }
        } else {
            map.extend(std::iter::repeat_n((start, end), width));
            last_width = width;
        }
    }
}
