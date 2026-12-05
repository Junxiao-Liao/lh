use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{model::ConfigEdit, surface::ConfigSurface};
use crate::{
    composer::Editor,
    models::{render_effort_panel, render_model_list_panel_at},
    selection::Selection,
    theme::Theme,
    ui::viewport::{LineWindow, ViewportCursor, ViewportHit},
    ui::{HitTarget, PanelTone, glyphs, tr, tr_replace},
};

#[derive(Clone, Copy)]
pub(super) struct ModelListViewport {
    pub start_line: usize,
    pub height: usize,
    pub total_items: usize,
    pub offset: usize,
    pub width: usize,
}

pub(super) fn build_edit_window(
    surface: &ConfigSurface,
    width: usize,
    viewport_height: usize,
    theme: &Theme,
) -> (LineWindow, Option<ModelListViewport>) {
    match &surface.edit {
        Some(ConfigEdit::ModelEffort(picker)) => {
            if picker.in_effort_stage() {
                let (effort_lines, effort_hits, effort_cursor) =
                    render_effort_panel(picker, width, true, theme);
                let hits = effort_hits
                    .into_iter()
                    .map(|(start, end, index)| ViewportHit {
                        line: 1,
                        start_col: start + 2,
                        end_col: end + 2,
                        target: HitTarget::ModelEffortOption(index),
                    })
                    .collect();
                let cursor = effort_cursor.map(|(line, prefix)| ViewportCursor {
                    line,
                    prefix_cols: prefix,
                    input_width: width.saturating_sub(4).max(1),
                });
                let follow_line = cursor.map(|cursor| cursor.line);
                return (
                    LineWindow {
                        lines: effort_lines,
                        hits,
                        cursor,
                        follow_line,
                    },
                    None,
                );
            }
            let list_budget = viewport_height.saturating_sub(5).max(4);
            let list = render_model_list_panel_at(
                picker,
                width,
                list_budget,
                true,
                theme,
                surface.model_list_scroll,
            );
            let list_viewport = ModelListViewport {
                start_line: list.list_start_line,
                height: list.list_height,
                total_items: list.total_items,
                offset: list.list_offset,
                width,
            };
            let row_hits = list.row_hits.clone();
            let hits: Vec<ViewportHit> = row_hits
                .iter()
                .copied()
                .map(|(line, position)| ViewportHit {
                    line,
                    start_col: 0,
                    end_col: width,
                    target: HitTarget::ModelRow(position),
                })
                .collect();
            let cursor = list.cursor.map(|(line, prefix)| ViewportCursor {
                line,
                prefix_cols: prefix,
                input_width: width.saturating_sub(4).max(1),
            });
            let follow_line = list
                .row_hits
                .iter()
                .find(|(_, position)| *position == picker.selection.selected_position())
                .map(|(line, _)| *line)
                .or_else(|| cursor.map(|cursor| cursor.line));
            (
                LineWindow {
                    lines: list.lines,
                    hits,
                    cursor,
                    follow_line,
                },
                Some(list_viewport),
            )
        }
        Some(ConfigEdit::NewKey { editor }) => edit_input_window(
            &tr(super::strings::TITLE_SET_RAW_KEY),
            &t!(super::strings::NEW_KEY_PROMPT),
            &tr(super::strings::LABEL_KEY),
            editor,
            width,
            theme,
        ),
        Some(ConfigEdit::NewModelProtocol { editor }) => edit_input_window(
            &tr(super::strings::TITLE_ADD_MODEL_PROTOCOL),
            &t!(super::strings::NEW_MODEL_PROTOCOL_PROMPT),
            &tr(super::strings::LABEL_MODEL_REF),
            editor,
            width,
            theme,
        ),
        Some(ConfigEdit::ModelProtocolChoice {
            model_ref,
            selection,
            filter_editor,
        }) => choice_window(
            model_ref,
            &tr(super::strings::TITLE_ADD_MODEL_PROTOCOL),
            selection,
            filter_editor,
            width,
            theme,
        ),
        Some(ConfigEdit::Value { key, label, editor }) => edit_input_window(
            label,
            key,
            &tr(super::strings::LABEL_VALUE),
            editor,
            width,
            theme,
        ),
        Some(ConfigEdit::Choice {
            key,
            label,
            selection,
            filter_editor,
        }) => choice_window(key, label, selection, filter_editor, width, theme),
        Some(ConfigEdit::ConfirmRevoke(entry)) => {
            let body = tr_replace(
                super::strings::CONFIRM_REVOKE_BODY,
                &[
                    ("{warn}", glyphs::WARN),
                    ("{scope}", super::grants::scope_label(entry.scope)),
                    ("{label}", &entry.label),
                ],
            );
            confirm_window(
                &tr(super::strings::TITLE_CONFIRM_REVOKE),
                &body,
                width,
                theme,
            )
        }
        Some(ConfigEdit::ConfirmRemoveExternal { name }) => {
            let body = tr_replace(
                super::strings::CONFIRM_REMOVE_BODY,
                &[
                    ("{warn}", glyphs::WARN),
                    ("{name}", name),
                    ("{scope}", surface.target_scope.as_str()),
                ],
            );
            confirm_window(
                &tr(super::strings::TITLE_CONFIRM_REMOVE),
                &body,
                width,
                theme,
            )
        }
        None => (LineWindow::new(Vec::new()), None),
    }
}

fn edit_input_window(
    title: &str,
    prompt: &str,
    input_label: &str,
    editor: &Editor,
    width: usize,
    theme: &Theme,
) -> (LineWindow, Option<ModelListViewport>) {
    let content_width = width.saturating_sub(4).max(1);
    let mut content = vec![
        Line::from(Span::styled(
            prompt.to_owned(),
            Style::default().fg(theme.text_muted),
        )),
        Line::default(),
    ];
    let input_line = content.len();
    content.push(render_edit_field(
        input_label,
        editor,
        true,
        content_width,
        theme,
    ));
    let lines = crate::ui::box_lines(
        Some(title),
        None,
        content,
        width,
        true,
        PanelTone::Default,
        theme,
    );
    let base_prefix = 2 + input_label.len() + 2;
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

fn choice_window(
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
            &tr(super::strings::LABEL_FILTER),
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
                tr_replace(
                    super::strings::CHOICE_EMPTY,
                    &[("{filter}", selection.filter())],
                )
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
        prefix_cols: 2 + "filter".len() + 2,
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

fn confirm_window(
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
        let placeholder = match label {
            "filter" => tr(super::strings::PROMPT_FILTER),
            "key" => tr(super::strings::PROMPT_KEY),
            "value" => tr(super::strings::PROMPT_VALUE),
            "model" => tr(super::strings::PROMPT_MODEL_REF),
            _ => String::new(),
        };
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
    let prefix_cols = 2 + label.len() + 2;
    let max_body = width.saturating_sub(prefix_cols + 2).max(10);
    let view_start = cursor.saturating_sub(max_body.saturating_sub(1));
    let view_end = (view_start + max_body).min(chars.len());
    let local_cursor = cursor.saturating_sub(view_start);
    let visible = &chars[view_start..view_end];

    let before: String = visible[..local_cursor.min(visible.len())].iter().collect();
    let cursor_ch = visible.get(local_cursor).copied().unwrap_or(' ');
    let after: String = if local_cursor + 1 < visible.len() {
        visible[local_cursor + 1..].iter().collect()
    } else {
        String::new()
    };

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
