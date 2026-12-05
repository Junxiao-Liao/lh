use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::{selection::Selection, theme::Theme};

use super::glyphs;

pub fn selection_lines(selection: &Selection, theme: &Theme) -> Vec<Line<'static>> {
    selection_lines_windowed(selection, selection.len().max(1), theme)
}

pub fn selection_lines_windowed(
    selection: &Selection,
    max_rows: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let focused = selection.selected_position();
    let (start, slice) = selection.window(max_rows);
    let total = selection.len();
    let mut lines: Vec<Line<'static>> = slice
        .into_iter()
        .enumerate()
        .map(|(offset, (_, label))| {
            let absolute = start + offset;
            let is_focused = absolute == focused;
            let marker = if is_focused {
                glyphs::FOCUS_GUTTER
            } else {
                glyphs::EMPTY_GUTTER
            };
            let marker_style = if is_focused {
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text)
            };
            let label_style = if is_focused {
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text)
            };
            Line::from(vec![
                Span::styled(marker, marker_style),
                Span::styled(label.to_owned(), label_style),
            ])
        })
        .collect();
    if total > max_rows && max_rows > 0 {
        let end = (start + max_rows).min(total);
        lines.push(Line::from(Span::styled(
            format!("  showing {}-{end} of {total}", start + 1),
            Style::default().fg(theme.text_faint),
        )));
    }
    lines
}
