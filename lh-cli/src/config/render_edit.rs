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
        Some(ConfigEdit::NewModelProtocol { editor }) => edit_input_window(
            &tr(super::strings::TITLE_ADD_MODEL_PROTOCOL),
            &t!(super::strings::NEW_MODEL_PROTOCOL_PROMPT),
            &tr(super::strings::LABEL_MODEL_REF),
            FieldKind::ModelRef,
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
            FieldKind::Value,
            editor,
            width,
            theme,
        ),
        Some(ConfigEdit::ExtensionDrawer(drawer)) => {
            extension_drawer_window(drawer, width, theme)
        }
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
        None => (LineWindow::new(Vec::new()), None),
    }
}

fn extension_drawer_window(
    drawer: &super::extension_drawer::ExtensionDrawerState,
    width: usize,
    theme: &Theme,
) -> (LineWindow, Option<ModelListViewport>) {
    let content_width = width.saturating_sub(4).max(1);
    let label_width = drawer
        .fields
        .iter()
        .map(|field| match field {
            super::extension_drawer::ExtensionDrawerField::Enabled => {
                crate::ui::display_width(&tr(super::strings::EXT_LABEL_ENABLED))
            }
            super::extension_drawer::ExtensionDrawerField::ConfigBool { decl }
            | super::extension_drawer::ExtensionDrawerField::ConfigEnum { decl }
            | super::extension_drawer::ExtensionDrawerField::ConfigText { decl } => {
                crate::ui::display_width(decl.label.as_deref().unwrap_or(&decl.name))
            }
            super::extension_drawer::ExtensionDrawerField::Secret { secret } => {
                crate::ui::display_width(secret.label.as_deref().unwrap_or(&secret.name))
            }
        })
        .max()
        .unwrap_or(14)
        .clamp(12, 26);

    let mut content: Vec<Line<'static>> = Vec::new();
    let header_desc = drawer
        .description
        .clone()
        .unwrap_or_else(|| tr(super::strings::DEFAULT_EXTENSION_DESCRIPTION));
    for wrapped in crate::ui::wrap_line(&header_desc, content_width) {
        content.push(Line::from(Span::styled(
            wrapped,
            Style::default().fg(theme.text_muted),
        )));
    }
    content.push(Line::from(Span::styled(
        tr(super::strings::EXT_DRAWER_HINT),
        Style::default().fg(theme.text_faint),
    )));
    content.push(Line::default());

    let mut cursor = None;
    let mut follow_line = None;
    let mut hits = Vec::new();

    for (index, field) in drawer.fields.iter().enumerate() {
        let focused = index == drawer.focused_field;
        let gutter = if focused {
            Span::styled(
                glyphs::FOCUS_GUTTER,
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::raw(glyphs::EMPTY_GUTTER)
        };
        let content_line_index = content.len();
        if focused {
            follow_line = Some(1 + content_line_index);
        }

        match field {
            super::extension_drawer::ExtensionDrawerField::Enabled => {
                let label = tr(super::strings::EXT_LABEL_ENABLED);
                let pad = " ".repeat(label_width.saturating_sub(crate::ui::display_width(&label)));
                let (glyph, text, color) = if drawer.enabled {
                    (glyphs::ON, tr(super::strings::STATE_ON), theme.success)
                } else {
                    (glyphs::OFF, tr(super::strings::STATE_OFF), theme.text_muted)
                };
                content.push(Line::from(vec![
                    gutter,
                    Span::styled(
                        format!("{label}{pad}  "),
                        Style::default().fg(if focused {
                            theme.text_strong
                        } else {
                            theme.text
                        }),
                    ),
                    Span::styled(format!("{glyph}  {text}"), Style::default().fg(color)),
                ]));
            }
            super::extension_drawer::ExtensionDrawerField::ConfigBool { decl } => {
                let label = decl.label.as_deref().unwrap_or(&decl.name);
                let pad = " ".repeat(label_width.saturating_sub(crate::ui::display_width(label)));
                let on = drawer.is_bool_on(&decl.name);
                let (glyph, text, color) = if on {
                    (glyphs::ON, tr(super::strings::STATE_ON), theme.success)
                } else {
                    (glyphs::OFF, tr(super::strings::STATE_OFF), theme.text_muted)
                };
                content.push(Line::from(vec![
                    gutter,
                    Span::styled(
                        format!("{label}{pad}  "),
                        Style::default().fg(if focused {
                            theme.text_strong
                        } else {
                            theme.text
                        }),
                    ),
                    Span::styled(format!("{glyph}  {text}"), Style::default().fg(color)),
                ]));
            }
            super::extension_drawer::ExtensionDrawerField::ConfigEnum { decl } => {
                let label = decl.label.as_deref().unwrap_or(&decl.name);
                let pad = " ".repeat(label_width.saturating_sub(crate::ui::display_width(label)));
                let value = drawer
                    .config_values
                    .get(&decl.name)
                    .map(String::as_str)
                    .unwrap_or("");
                let error = drawer.field_error(&decl.name);
                let value_style = if error.is_some() {
                    Style::default().fg(theme.warning)
                } else if focused {
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(theme.text)
                };
                content.push(Line::from(vec![
                    gutter,
                    Span::styled(
                        format!("{label}{pad}  "),
                        Style::default().fg(if focused {
                            theme.text_strong
                        } else {
                            theme.text
                        }),
                    ),
                    Span::styled(format!("\u{2039} {value} \u{203a}"), value_style),
                ]));
                if focused {
                    push_field_details(&mut content, decl, error.as_deref(), content_width, theme);
                }
            }
            super::extension_drawer::ExtensionDrawerField::ConfigText { decl } => {
                let label = decl.label.as_deref().unwrap_or(&decl.name);
                let pad = " ".repeat(label_width.saturating_sub(crate::ui::display_width(label)));
                if focused && let Some(editor) = &drawer.editor {
                    let line = render_drawer_input_line(
                        &format!("{label}{pad}"),
                        editor,
                        decl.placeholder.as_deref().unwrap_or(""),
                        false,
                        content_width,
                        theme,
                    );
                    content.push(line);
                    cursor = Some(ViewportCursor {
                        line: 1 + content_line_index,
                        prefix_cols: 2 + label_width + 2,
                        input_width: content_width,
                    });
                } else {
                    let raw = drawer
                        .config_values
                        .get(&decl.name)
                        .map(String::as_str)
                        .unwrap_or("");
                    let error = drawer.field_error(&decl.name);
                    let display = if raw.trim().is_empty() {
                        decl.placeholder
                            .clone()
                            .unwrap_or_else(|| tr(super::strings::STATE_UNSET))
                    } else {
                        raw.to_owned()
                    };
                    let mut spans = vec![
                        gutter,
                        Span::styled(
                            format!("{label}{pad}  "),
                            Style::default().fg(if focused {
                                theme.text_strong
                            } else {
                                theme.text
                            }),
                        ),
                        Span::styled(
                            display,
                            Style::default().fg(if error.is_some() {
                                theme.warning
                            } else if raw.trim().is_empty() {
                                theme.text_faint
                            } else {
                                theme.text_strong
                            }),
                        ),
                    ];
                    if decl.required && raw.trim().is_empty() {
                        spans.push(Span::styled(
                            format!(" ({})", tr(super::strings::EXT_REQUIRED_MARKER)),
                            Style::default().fg(theme.warning),
                        ));
                    }
                    content.push(Line::from(spans));
                }
                if focused {
                    let error = drawer.field_error(&decl.name);
                    push_field_details(&mut content, decl, error.as_deref(), content_width, theme);
                }
            }
            super::extension_drawer::ExtensionDrawerField::Secret { secret } => {
                let label = secret.label.as_deref().unwrap_or(&secret.name);
                let pad = " ".repeat(label_width.saturating_sub(crate::ui::display_width(label)));
                if focused && let Some(editor) = &drawer.editor {
                    let line = render_drawer_input_line(
                        &format!("{label}{pad}"),
                        editor,
                        &tr(super::strings::EXT_SECRET_PLACEHOLDER),
                        true,
                        content_width,
                        theme,
                    );
                    content.push(line);
                    cursor = Some(ViewportCursor {
                        line: 1 + content_line_index,
                        prefix_cols: 2 + label_width + 2,
                        input_width: content_width,
                    });
                } else {
                    let (state_text, color) = if drawer.secret_values.contains_key(&secret.name) {
                        (tr(super::strings::EXT_SECRET_PENDING), theme.accent)
                    } else if secret.configured {
                        (tr(super::strings::STATE_CONFIGURED), theme.success)
                    } else {
                        (
                            tr(super::strings::STATE_MISSING),
                            if secret.required {
                                theme.warning
                            } else {
                                theme.text_muted
                            },
                        )
                    };
                    let mut spans = vec![
                        gutter,
                        Span::styled(
                            format!("{label}{pad}  "),
                            Style::default().fg(if focused {
                                theme.text_strong
                            } else {
                                theme.text
                            }),
                        ),
                        Span::styled(state_text, Style::default().fg(color)),
                        Span::styled(
                            format!("  ({})", secret.env_var),
                            Style::default().fg(theme.text_faint),
                        ),
                    ];
                    if secret.required && !drawer.secret_configured_after_edits(&secret.name) {
                        spans.push(Span::styled(
                            format!(" [{}]", tr(super::strings::EXT_REQUIRED_MARKER)),
                            Style::default().fg(theme.warning),
                        ));
                    }
                    content.push(Line::from(spans));
                }
                if focused && let Some(description) = &secret.description {
                    for wrapped in crate::ui::wrap_line(description, content_width.saturating_sub(4))
                    {
                        content.push(Line::from(Span::styled(
                            format!("    {wrapped}"),
                            Style::default().fg(theme.text_faint),
                        )));
                    }
                }
            }
        }
        hits.push(ViewportHit {
            line: 1 + content_line_index,
            start_col: 0,
            end_col: width,
            target: HitTarget::ConfigBodyRow(index),
        });
    }

    if let Some(note) = &drawer.validation_note {
        content.push(Line::default());
        for wrapped in crate::ui::wrap_line(note, content_width) {
            content.push(Line::from(Span::styled(
                wrapped,
                Style::default().fg(theme.text_muted),
            )));
        }
    }

    let title = format!(
        "{} v{} - {}",
        drawer.extension_name, drawer.version, drawer.source_label
    );
    let lines = crate::ui::box_lines(
        Some(&title),
        None,
        content,
        width,
        true,
        PanelTone::Default,
        theme,
    );
    (
        LineWindow {
            lines,
            hits,
            cursor,
            follow_line,
        },
        None,
    )
}

fn push_field_details(
    content: &mut Vec<Line<'static>>,
    decl: &lh_core::api::extensions::ConfigKeyDecl,
    error: Option<&str>,
    content_width: usize,
    theme: &Theme,
) {
    let wrap_width = content_width.saturating_sub(4).max(8);
    let mut meta = Vec::new();
    meta.push(decl.value_type.clone());
    if decl.required {
        meta.push(tr(super::strings::EXT_REQUIRED_MARKER));
    }
    if let Some(default) = &decl.default
        && !default.is_empty()
    {
        meta.push(
            t!(
                super::strings::EXT_DEFAULT_LABEL,
                value = default.as_str()
            )
            .to_string(),
        );
    }
    if !decl.options.is_empty() {
        let joined = decl.options.join("|");
        meta.push(
            t!(
                super::strings::EXT_OPTIONS_LABEL,
                options = joined.as_str()
            )
            .to_string(),
        );
    }
    if decl.min.is_some() || decl.max.is_some() {
        let min_text = decl.min.map_or_else(String::new, |v| v.to_string());
        let max_text = decl.max.map_or_else(String::new, |v| v.to_string());
        meta.push(
            t!(
                super::strings::EXT_RANGE_LABEL,
                min = min_text.as_str(),
                max = max_text.as_str()
            )
            .to_string(),
        );
    }
    content.push(Line::from(Span::styled(
        format!("    {}", meta.join(" · ")),
        Style::default().fg(theme.text_faint),
    )));
    if let Some(desc) = &decl.description {
        for wrapped in crate::ui::wrap_line(desc, wrap_width) {
            content.push(Line::from(Span::styled(
                format!("    {wrapped}"),
                Style::default().fg(theme.text_muted),
            )));
        }
    }
    if let Some(error) = error {
        for wrapped in crate::ui::wrap_line(error, wrap_width) {
            content.push(Line::from(Span::styled(
                format!("    {wrapped}"),
                Style::default().fg(theme.warning),
            )));
        }
    }
}

fn render_drawer_input_line(
    label: &str,
    editor: &Editor,
    placeholder: &str,
    masked: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let mut spans = vec![
        Span::styled(
            glyphs::FOCUS_GUTTER,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("{label}  "),
            Style::default().fg(theme.text_strong),
        ),
    ];
    if editor.is_empty() {
        spans.push(Span::styled(
            " ",
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::REVERSED),
        ));
        if !placeholder.is_empty() {
            spans.push(Span::styled(
                placeholder.to_owned(),
                Style::default().fg(theme.text_faint),
            ));
        }
        return Line::from(spans);
    }
    let raw = editor.text();
    let chars: Vec<char> = if masked {
        vec!['•'; raw.chars().count()]
    } else {
        raw.chars().collect()
    };
    let cursor = editor.cursor().1.min(chars.len());
    let prefix_cols = 2 + crate::ui::display_width(label) + 2;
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
    spans.push(Span::styled(
        cursor_ch.to_string(),
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::REVERSED),
    ));
    if !after.is_empty() {
        spans.push(Span::styled(after, Style::default().fg(theme.text_strong)));
    }
    Line::from(spans)
}

fn edit_input_window(
    title: &str,
    prompt: &str,
    input_label: &str,
    input_kind: FieldKind,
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
        input_kind,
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
    let base_prefix = 2 + crate::ui::display_width(input_label) + 2;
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
        prefix_cols: 2 + crate::ui::display_width(&tr(super::strings::LABEL_FILTER)) + 2,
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

#[derive(Clone, Copy)]
pub(super) enum FieldKind {
    Value,
    Filter,
    ModelRef,
}

impl FieldKind {
    fn placeholder(self) -> String {
        match self {
            Self::Value => tr(super::strings::PROMPT_VALUE),
            Self::Filter => tr(super::strings::PROMPT_FILTER),
            Self::ModelRef => tr(super::strings::PROMPT_MODEL_REF),
        }
    }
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
