use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use unicode_segmentation::UnicodeSegmentation;

use super::rendered_line::RenderedLine;
use crate::{theme::Theme, ui::text::grapheme_display_width};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragSelection {
    pub anchor_line: usize,
    pub anchor_col: usize,
    pub focus_line: usize,
    pub focus_col: usize,
    pub dragging: bool,
}

impl DragSelection {
    pub fn start(line: usize, col: usize) -> Self {
        Self {
            anchor_line: line,
            anchor_col: col,
            focus_line: line,
            focus_col: col,
            dragging: true,
        }
    }

    pub fn update(&mut self, line: usize, col: usize) {
        self.focus_line = line;
        self.focus_col = col;
    }

    pub fn finish(&mut self, line: usize, col: usize) {
        self.focus_line = line;
        self.focus_col = col;
        self.dragging = false;
    }

    pub fn is_non_empty(&self) -> bool {
        self.anchor_line != self.focus_line || self.anchor_col != self.focus_col
    }

    pub fn ordered(&self) -> ((usize, usize), (usize, usize)) {
        if (self.anchor_line, self.anchor_col) <= (self.focus_line, self.focus_col) {
            (
                (self.anchor_line, self.anchor_col),
                (self.focus_line, self.focus_col),
            )
        } else {
            (
                (self.focus_line, self.focus_col),
                (self.anchor_line, self.anchor_col),
            )
        }
    }
}

pub fn extract_markdown(lines: &[RenderedLine], selection: &DragSelection) -> Option<String> {
    if !selection.is_non_empty() || lines.is_empty() {
        return None;
    }
    let ((start_line, start_col), (end_line, end_col)) = selection.ordered();
    let last_valid = lines.len().saturating_sub(1);
    let from = start_line.min(last_valid);
    let to = end_line.min(last_valid);
    let mut output = String::new();
    let mut has_prev = false;
    for (abs_line, rendered) in lines.iter().enumerate().take(to + 1).skip(from) {
        let width = rendered.visible_width();
        let line_start = if abs_line == from { start_col } else { 0 };
        let line_end = if abs_line == to { end_col } else { width };
        let slice = rendered.slice_source(line_start, line_end);
        if has_prev {
            if let Some(join) = rendered.join_with_previous {
                output.push_str(join);
            } else {
                output.push('\n');
            }
        }
        output.push_str(slice);
        has_prev = true;
    }
    if output.is_empty() {
        None
    } else {
        Some(output)
    }
}

pub fn apply_highlight(
    lines: &[RenderedLine],
    viewport_start_line: usize,
    selection: Option<&DragSelection>,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let Some(sel) = selection.filter(|sel| sel.is_non_empty()) else {
        return lines.iter().map(|rendered| rendered.line.clone()).collect();
    };
    let ((start_line, start_col), (end_line, end_col)) = sel.ordered();
    lines
        .iter()
        .enumerate()
        .map(|(offset, rendered)| {
            let abs_line = viewport_start_line + offset;
            if abs_line < start_line || abs_line > end_line {
                return rendered.line.clone();
            }
            let width = rendered.visible_width();
            let from = if abs_line == start_line { start_col } else { 0 };
            let to = if abs_line == end_line { end_col } else { width };
            highlight_line(&rendered.line, from, to, theme)
        })
        .collect()
}

fn highlight_line(line: &Line<'static>, from: usize, to: usize, theme: &Theme) -> Line<'static> {
    if from >= to {
        return line.clone();
    }
    let selected_style = Style::default()
        .fg(theme.text_strong)
        .add_modifier(Modifier::REVERSED);
    let mut out_spans = Vec::new();
    let mut col = 0usize;
    let mut previous_inside = false;
    for span in &line.spans {
        let mut normal_buf = String::new();
        let mut selected_buf = String::new();
        for grapheme in span.content.graphemes(true) {
            let cw = grapheme_display_width(grapheme);
            let inside = if cw == 0 {
                previous_inside
            } else {
                col + cw > from && col < to
            };
            if inside {
                if !normal_buf.is_empty() {
                    out_spans.push(Span::styled(std::mem::take(&mut normal_buf), span.style));
                }
                selected_buf.push_str(grapheme);
            } else {
                if !selected_buf.is_empty() {
                    out_spans.push(Span::styled(
                        std::mem::take(&mut selected_buf),
                        selected_style,
                    ));
                }
                normal_buf.push_str(grapheme);
            }
            previous_inside = inside;
            col += cw;
        }
        if !normal_buf.is_empty() {
            out_spans.push(Span::styled(normal_buf, span.style));
        }
        if !selected_buf.is_empty() {
            out_spans.push(Span::styled(selected_buf, selected_style));
        }
    }
    Line::from(out_spans)
}
