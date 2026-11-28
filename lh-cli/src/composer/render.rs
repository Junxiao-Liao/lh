use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::editor::Editor;
use crate::{theme::Theme, transcript::char_display_width};

pub struct RenderedComposer {
    pub lines: Vec<Line<'static>>,
    pub cursor_col: u16,
    pub cursor_row: u16,
}

pub fn visual_line_count(editor: &Editor, width: usize) -> u16 {
    let body_width = width.saturating_sub(2).max(1);
    let mut total = 0usize;
    for text in editor.lines() {
        total += wrap_chars(text, body_width).len();
    }
    total.max(1) as u16
}

pub fn render_editor(
    editor: &Editor,
    width: usize,
    max_height: usize,
    theme: &Theme,
    focused: bool,
    placeholder: Option<&str>,
) -> RenderedComposer {
    let body_width = width.saturating_sub(2).max(1);
    let (cursor_line, cursor_offset) = editor.cursor();

    if editor.is_empty()
        && let Some(hint) = placeholder
    {
        let prefix = Span::styled(
            "> ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        );
        let body = if focused {
            let mut chars = hint.chars();
            let first = chars.next().unwrap_or(' ');
            let rest: String = chars.collect();
            vec![
                prefix,
                Span::styled(
                    first.to_string(),
                    Style::default()
                        .fg(theme.text_faint)
                        .add_modifier(Modifier::REVERSED),
                ),
                Span::styled(rest, Style::default().fg(theme.text_faint)),
            ]
        } else {
            vec![
                prefix,
                Span::styled(hint.to_owned(), Style::default().fg(theme.text_faint)),
            ]
        };
        return RenderedComposer {
            lines: vec![Line::from(body)],
            cursor_col: 2,
            cursor_row: 0,
        };
    }

    let mut visual_rows: Vec<(bool, Vec<char>, Option<usize>)> = Vec::new();
    let mut cursor_visual_row = 0usize;
    let mut cursor_visual_col = 2usize;

    for (line_idx, text) in editor.lines().iter().enumerate() {
        let chunks = wrap_chars(text, body_width);
        let mut char_start = 0usize;
        for (chunk_idx, chunk) in chunks.iter().enumerate() {
            let chunk_len = chunk.len();
            let is_first = line_idx == 0 && chunk_idx == 0;
            let is_last_chunk = chunk_idx + 1 == chunks.len();
            let cursor_in_chunk = if line_idx == cursor_line {
                if cursor_offset >= char_start && cursor_offset < char_start + chunk_len {
                    Some(cursor_offset - char_start)
                } else if is_last_chunk && cursor_offset == char_start + chunk_len {
                    Some(chunk_len)
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(local_col) = cursor_in_chunk {
                cursor_visual_row = visual_rows.len();
                let col_width: usize = chunk[..local_col]
                    .iter()
                    .map(|ch| char_display_width(*ch))
                    .sum();
                cursor_visual_col = 2 + col_width;
            }
            visual_rows.push((is_first, chunk.clone(), cursor_in_chunk));
            char_start += chunk_len;
        }
    }

    let visible_height = max_height.max(1);
    let scroll_top = if visual_rows.len() <= visible_height {
        0
    } else if cursor_visual_row >= visible_height {
        cursor_visual_row + 1 - visible_height
    } else {
        0
    };
    let end = (scroll_top + visible_height).min(visual_rows.len());
    let mut lines = Vec::with_capacity(end - scroll_top);

    for (is_first, chunk, cursor_in_chunk) in &visual_rows[scroll_top..end] {
        let prefix = if *is_first { "> " } else { "  " };
        let mut spans = vec![Span::styled(
            prefix,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )];
        if focused
            && let Some(local_col) = *cursor_in_chunk
        {
            let before: String = chunk[..local_col.min(chunk.len())].iter().collect();
            if !before.is_empty() {
                spans.push(Span::styled(before, Style::default().fg(theme.text)));
            }
            let cursor_char = chunk.get(local_col).copied().unwrap_or(' ');
            spans.push(Span::styled(
                cursor_char.to_string(),
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::REVERSED),
            ));
            if local_col + 1 < chunk.len() {
                let after: String = chunk[local_col + 1..].iter().collect();
                spans.push(Span::styled(after, Style::default().fg(theme.text)));
            }
        } else {
            let body: String = chunk.iter().collect();
            spans.push(Span::styled(body, Style::default().fg(theme.text)));
        }
        lines.push(Line::from(spans));
    }

    RenderedComposer {
        lines,
        cursor_col: (cursor_visual_col as u16).min(width.saturating_sub(1) as u16),
        cursor_row: cursor_visual_row.saturating_sub(scroll_top) as u16,
    }
}

fn wrap_chars(text: &str, body_width: usize) -> Vec<Vec<char>> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return vec![Vec::new()];
    }
    let mut chunks = Vec::new();
    let mut current = Vec::new();
    let mut used = 0usize;
    for ch in chars {
        let cw = char_display_width(ch).max(1);
        if used + cw > body_width && !current.is_empty() {
            chunks.push(std::mem::take(&mut current));
            used = 0;
        }
        current.push(ch);
        used += cw;
    }
    chunks.push(current);
    chunks
}
