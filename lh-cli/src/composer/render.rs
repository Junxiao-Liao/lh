use std::ops::Range;

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    drawn_rows::{DrawnRow, EOL_CURSOR_WIDTH, GUTTER_WIDTH, drawn_rows, row_of_position},
    editor::Editor,
    paste_pills::{PastePills, is_pill},
};
use crate::{
    theme::Theme,
    ui::{
        glyphs::{EMPTY_GUTTER, FOCUS_GUTTER},
        truncate_ellipsis,
    },
};

pub struct WordInLine {
    pub line: usize,
    pub columns: Range<usize>,
}

impl WordInLine {
    fn contains(&self, (line, column): (usize, usize)) -> bool {
        self.line == line && self.columns.contains(&column)
    }
}

#[derive(Clone, Copy)]
pub struct ComposerLook<'a> {
    pub theme: &'a Theme,
    pub focused: bool,
    pub placeholder: Option<&'a str>,
    pub highlighted: &'a [WordInLine],
}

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
    look: &ComposerLook<'_>,
) -> RenderedComposer {
    let ComposerLook {
        theme,
        focused,
        placeholder,
        highlighted,
    } = *look;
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
        let max_hint_width = width.saturating_sub(GUTTER_WIDTH + EOL_CURSOR_WIDTH);
        let body = vec![
            prefix,
            Span::styled(
                truncate_ellipsis(hint, max_hint_width),
                Style::default().fg(theme.text_faint),
            ),
        ];
        return RenderedComposer {
            lines: vec![Line::from(body)],
            cursor_col: GUTTER_WIDTH.min(width.saturating_sub(1)) as u16,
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
                .chain(typed_spans(row, highlighted, editor.pills(), theme))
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

fn typed_spans(
    row: &DrawnRow,
    highlighted: &[WordInLine],
    pills: &PastePills,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let (line, first_column) = row.start;
    let is_highlighted = |index: usize| {
        highlighted
            .iter()
            .any(|word| word.contains((line, first_column + index)))
    };
    let characters: Vec<(char, bool)> = row
        .characters
        .iter()
        .enumerate()
        .map(|(index, character)| (*character, is_highlighted(index)))
        .collect();
    characters
        .chunk_by(|left, right| left.1 == right.1 && !is_pill(left.0) && !is_pill(right.0))
        .filter_map(|run| {
            let (first, highlighted) = *run.first()?;
            Some(match pills.label(first) {
                Some(label) => Span::styled(label.to_owned(), theme.accent),
                None => Span::styled(
                    run.iter()
                        .map(|(character, _)| *character)
                        .collect::<String>(),
                    if highlighted {
                        highlighted_style(theme)
                    } else {
                        Style::default().fg(theme.text)
                    },
                ),
            })
        })
        .collect()
}

fn highlighted_style(theme: &Theme) -> Style {
    Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
}
