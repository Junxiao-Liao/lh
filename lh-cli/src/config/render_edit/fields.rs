use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::ModelListViewport;
use crate::{
    composer::Editor,
    config::strings,
    selection::Selection,
    theme::Theme,
    ui::{
        HitTarget, PanelTone, glyphs, tr, tr_replace,
        viewport::{LineWindow, ViewportCursor, ViewportHit},
    },
};

pub(super) struct EditInputSpec<'a> {
    pub(super) title: &'a str,
    pub(super) prompt: &'a str,
    pub(super) input_label: &'a str,
    pub(super) input_kind: FieldKind,
    pub(super) editor: &'a Editor,
}

#[derive(Clone, Copy)]
pub(super) enum FieldKind {
    Value,
    Filter,
    ModelRef,
}

impl FieldKind {
    fn placeholder(self) -> String {
        match self {
            Self::Value => tr(strings::PROMPT_VALUE),
            Self::Filter => tr(strings::PROMPT_FILTER),
            Self::ModelRef => tr(strings::PROMPT_MODEL_REF),
        }
    }
}

pub(super) fn edit_input_window(
    spec: &EditInputSpec<'_>,
    width: usize,
    theme: &Theme,
) -> (LineWindow, Option<ModelListViewport>) {
    let content_width = width.saturating_sub(4).max(1);
    let mut content = vec![
        Line::from(Span::styled(
            spec.prompt.to_owned(),
            Style::default().fg(theme.text_muted),
        )),
        Line::default(),
    ];
    let input_line = content.len();
    content.push(render_edit_field(
        spec.input_label,
        spec.input_kind,
        spec.editor,
        true,
        content_width,
        theme,
    ));
    let lines = crate::ui::box_lines(
        Some(spec.title),
        None,
        content,
        width,
        true,
        PanelTone::Default,
        theme,
    );
    let base_prefix = 2 + crate::ui::display_width(spec.input_label) + 2;
    let cursor = ViewportCursor {
        line: 1 + input_line,
        prefix_cols: base_prefix,
        input_width: content_width,
    };
    (
        LineWindow {
            lines,
            hits: Vec::new(),
            cursor: Some(cursor),
            follow_line: Some(cursor.line),
        },
        None,
    )
}

pub(super) fn choice_window(
    key: &str,
    label: &str,
    selection: &Selection,
    filter_editor: &Editor,
    width: usize,
    theme: &Theme,
) -> (LineWindow, Option<ModelListViewport>) {
    let content_width = width.saturating_sub(4).max(1);
    let mut content = vec![
        Line::from(Span::styled(
            key.to_owned(),
            Style::default().fg(theme.text_faint),
        )),
        render_edit_field(
            &tr(strings::LABEL_FILTER),
            FieldKind::Filter,
            filter_editor,
            true,
            content_width,
            theme,
        ),
        Line::default(),
    ];
    let input_content_line = 1;
    let first_choice_line = content.len();
    let focused = selection.selected_position();
    let mut follow_content_line = None;
    let mut choice_hits = Vec::new();
    for (position, (_, choice)) in selection.visible().into_iter().enumerate() {
        let is_focused = position == focused;
        if is_focused {
            follow_content_line = Some(content.len());
        }
        let gutter = if is_focused {
            Span::styled(
                glyphs::FOCUS_GUTTER,
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::raw(glyphs::EMPTY_GUTTER)
        };
        let style = if is_focused {
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        content.push(Line::from(vec![
            gutter,
            Span::styled(choice.to_owned(), style),
        ]));
        choice_hits.push((content.len() - 1, position));
    }
    if selection.is_empty() {
        content.push(Line::from(Span::styled(
            format!(
                "{}{}",
                glyphs::EMPTY_GUTTER,
                tr_replace(strings::CHOICE_EMPTY, &[("{filter}", selection.filter())])
            ),
            Style::default().fg(theme.warning),
        )));
    }
    let lines = crate::ui::box_lines(
        Some(label),
        None,
        content,
        width,
        true,
        PanelTone::Default,
        theme,
    );
    let hits = choice_hits
        .into_iter()
        .filter(|(line, _)| *line >= first_choice_line)
        .map(|(line, position)| ViewportHit {
            line: 1 + line,
            start_col: 0,
            end_col: width,
            target: HitTarget::ConfigChoiceRow(position),
        })
        .collect();
    let cursor = ViewportCursor {
        line: 1 + input_content_line,
        prefix_cols: 2 + crate::ui::display_width(&tr(strings::LABEL_FILTER)) + 2,
        input_width: content_width,
    };
    (
        LineWindow {
            lines,
            hits,
            cursor: Some(cursor),
            follow_line: follow_content_line.map(|line| 1 + line),
        },
        None,
    )
}

pub(super) fn confirm_window(
    title: &str,
    body: &str,
    width: usize,
    theme: &Theme,
) -> (LineWindow, Option<ModelListViewport>) {
    let lines = crate::ui::box_lines(
        Some(title),
        None,
        vec![Line::from(Span::styled(
            body.to_owned(),
            Style::default()
                .fg(theme.warning)
                .add_modifier(Modifier::BOLD),
        ))],
        width,
        true,
        PanelTone::Warning,
        theme,
    );
    (
        LineWindow {
            lines,
            hits: Vec::new(),
            cursor: None,
            follow_line: Some(0),
        },
        None,
    )
}

fn render_edit_field(
    label: &str,
    kind: FieldKind,
    editor: &Editor,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let mut spans = vec![
        Span::raw(glyphs::EMPTY_GUTTER),
        Span::styled(
            format!("{label}  "),
            Style::default().fg(if focused {
                theme.text_muted
            } else {
                theme.text_faint
            }),
        ),
    ];

    if editor.is_empty() {
        if focused {
            spans.push(Span::styled(
                " ",
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::REVERSED),
            ));
        }
        let placeholder = kind.placeholder();
        if !placeholder.is_empty() {
            spans.push(Span::styled(
                placeholder,
                Style::default().fg(theme.text_faint),
            ));
        }
        return Line::from(spans);
    }

    let text = editor.text();
    let chars: Vec<char> = text.chars().collect();
    let cursor = editor.cursor().1.min(chars.len());
    let prefix_cols = 2 + crate::ui::display_width(label) + 2;
    let max_body = width.saturating_sub(prefix_cols + 2).max(10);
    let view_start = cursor.saturating_sub(max_body.saturating_sub(1));
    let view_end = (view_start + max_body).min(chars.len());
    let local_cursor = cursor.saturating_sub(view_start);
    let visible = chars.get(view_start..view_end).unwrap_or(&[]);

    let before: String = visible
        .get(..local_cursor.min(visible.len()))
        .unwrap_or(&[])
        .iter()
        .collect();
    let cursor_ch = visible.get(local_cursor).copied().unwrap_or(' ');
    let after: String = visible
        .get(local_cursor.saturating_add(1)..)
        .unwrap_or(&[])
        .iter()
        .collect();

    if !before.is_empty() {
        spans.push(Span::styled(before, Style::default().fg(theme.text_strong)));
    }
    if focused {
        spans.push(Span::styled(
            cursor_ch.to_string(),
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::REVERSED),
        ));
    } else if local_cursor < visible.len() {
        spans.push(Span::styled(
            cursor_ch.to_string(),
            Style::default().fg(theme.text),
        ));
    }
    if !after.is_empty() {
        spans.push(Span::styled(after, Style::default().fg(theme.text_strong)));
    }
    Line::from(spans)
}
