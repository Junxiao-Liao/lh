use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    drawn_rows::{GUTTER_WIDTH, drawn_rows, row_of_position},
    editor::Editor,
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
    drawn_rows(editor, width).len() as u16
}

pub fn render_editor(
    editor: &Editor,
    width: usize,
    max_height: usize,
    theme: &Theme,
    focused: bool,
    placeholder: Option<&str>,
) -> RenderedComposer {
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
            cursor_col: GUTTER_WIDTH as u16,
            cursor_row: 0,
            scroll_top: 0,
        };
    }

    let rows = drawn_rows(editor, width);
    let cursor_row = row_of_position(&rows, editor.cursor());
    let cursor_column = rows.get(cursor_row).map_or(0, |row| {
        GUTTER_WIDTH + row.column_of(editor.cursor(), editor.pills())
    });
    let visible_height = max_height.max(1);
    let scroll_top = (cursor_row + 1).saturating_sub(visible_height);
    let gutter_style = if focused {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_faint)
    };
    let lines = rows
        .iter()
        .enumerate()
        .skip(scroll_top)
        .take(visible_height)
        .map(|(index, row)| {
            let gutter = if index == 0 {
                FOCUS_GUTTER
            } else {
                EMPTY_GUTTER
            };
            std::iter::once(Span::styled(gutter, gutter_style))
                .chain(typed_spans(&row.characters, editor.pills(), theme))
                .collect()
        })
        .collect();

    RenderedComposer {
        lines,
        cursor_col: cursor_column.min(width.saturating_sub(1)) as u16,
        cursor_row: (cursor_row - scroll_top) as u16,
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
