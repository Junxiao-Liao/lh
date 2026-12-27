use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    editor::Editor,
    hit_test::wrap_chars,
    paste_pills::{PastePills, is_pill},
};
use crate::{
    theme::Theme,
    ui::glyphs::{EMPTY_GUTTER, FOCUS_GUTTER},
};

pub struct RenderedComposer {
    pub lines: Vec<Line<'static>>,
    pub cursor_col: u16,
    pub cursor_row: u16,
    pub scroll_top: usize,
}

pub fn visual_line_count(editor: &Editor, width: usize) -> u16 {
    let body_width = width.saturating_sub(2).max(1);
    let mut total = 0usize;
    for text in editor.lines() {
        total += wrap_chars(text, body_width, editor.pills()).len();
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
            FOCUS_GUTTER,
            if focused {
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text_faint)
            },
        );
        let body = vec![
            prefix,
            Span::styled(hint.to_owned(), Style::default().fg(theme.text_faint)),
        ];
        return RenderedComposer {
            lines: vec![Line::from(body)],
            cursor_col: 2,
            cursor_row: 0,
            scroll_top: 0,
        };
    }

    let mut visual_rows: Vec<(bool, Vec<char>, Option<usize>)> = Vec::new();
    let mut cursor_visual_row = 0usize;
    let mut cursor_visual_col = 2usize;

    for (line_idx, text) in editor.lines().iter().enumerate() {
        let chunks = wrap_chars(text, body_width, editor.pills());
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
                let col_width: usize = chunk
                    .get(..local_col)
                    .unwrap_or_default()
                    .iter()
                    .map(|ch| editor.pills().width_of(*ch))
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

    for (is_first, chunk, _) in visual_rows.get(scroll_top..end).unwrap_or_default() {
        let prefix = if *is_first {
            FOCUS_GUTTER
        } else {
            EMPTY_GUTTER
        };
        let prompt_style = if focused {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text_faint)
        };
        let mut spans = vec![Span::styled(prefix, prompt_style)];
        spans.extend(typed_spans(chunk, editor.pills(), theme));
        lines.push(Line::from(spans));
    }

    RenderedComposer {
        lines,
        cursor_col: (cursor_visual_col as u16).min(width.saturating_sub(1) as u16),
        cursor_row: cursor_visual_row.saturating_sub(scroll_top) as u16,
        scroll_top,
    }
}

fn typed_spans<'a>(
    characters: &'a [char],
    pills: &'a PastePills,
    theme: &'a Theme,
) -> impl Iterator<Item = Span<'static>> + 'a {
    characters
        .chunk_by(|left, right| !is_pill(*left) && !is_pill(*right))
        .map(|run| {
            run.first()
                .and_then(|character| pills.label(*character))
                .map_or_else(
                    || Span::styled(run.iter().collect::<String>(), theme.text),
                    |label| Span::styled(label.to_owned(), theme.accent),
                )
        })
}
