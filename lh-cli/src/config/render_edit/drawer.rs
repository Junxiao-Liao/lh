use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::ModelListViewport;
use crate::{
    composer::Editor,
    config::{
        extension_drawer::{ExtensionDrawerField, ExtensionDrawerState},
        strings,
    },
    theme::Theme,
    ui::{
        HitTarget, PanelTone, glyphs, tr,
        viewport::{LineWindow, ViewportCursor, ViewportHit},
    },
};

pub(super) fn extension_drawer_window(
    drawer: &ExtensionDrawerState,
    width: usize,
    theme: &Theme,
) -> (LineWindow, Option<ModelListViewport>) {
    let content_width = width.saturating_sub(4).max(1);
    let label_width = drawer
        .fields
        .iter()
        .map(|field| match field {
            ExtensionDrawerField::Enabled => crate::ui::display_width(&tr(strings::EXT_LABEL_ENABLED)),
            ExtensionDrawerField::ConfigBool { decl }
            | ExtensionDrawerField::ConfigEnum { decl }
            | ExtensionDrawerField::ConfigText { decl } => {
                crate::ui::display_width(decl.label.as_deref().unwrap_or(&decl.name))
            }
            ExtensionDrawerField::Secret { secret } => {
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
        .unwrap_or_else(|| tr(strings::DEFAULT_EXTENSION_DESCRIPTION));
    for wrapped in crate::ui::wrap_line(&header_desc, content_width) {
        content.push(Line::from(Span::styled(
            wrapped,
            Style::default().fg(theme.text_muted),
        )));
    }
    content.push(Line::from(Span::styled(
        tr(strings::EXT_DRAWER_HINT),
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
            ExtensionDrawerField::Enabled => {
                let label = tr(strings::EXT_LABEL_ENABLED);
                let pad = " ".repeat(label_width.saturating_sub(crate::ui::display_width(&label)));
                let (glyph, text, color) = if drawer.enabled {
                    (glyphs::ON, tr(strings::STATE_ON), theme.success)
                } else {
                    (glyphs::OFF, tr(strings::STATE_OFF), theme.text_muted)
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
            ExtensionDrawerField::ConfigBool { decl } => {
                let label = decl.label.as_deref().unwrap_or(&decl.name);
                let pad = " ".repeat(label_width.saturating_sub(crate::ui::display_width(label)));
                let on = drawer.is_bool_on(&decl.name);
                let (glyph, text, color) = if on {
                    (glyphs::ON, tr(strings::STATE_ON), theme.success)
                } else {
                    (glyphs::OFF, tr(strings::STATE_OFF), theme.text_muted)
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
            ExtensionDrawerField::ConfigEnum { decl } => {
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
            ExtensionDrawerField::ConfigText { decl } => {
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
                            .unwrap_or_else(|| tr(strings::STATE_UNSET))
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
                            format!(" ({})", tr(strings::EXT_REQUIRED_MARKER)),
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
            ExtensionDrawerField::Secret { secret } => {
                let label = secret.label.as_deref().unwrap_or(&secret.name);
                let pad = " ".repeat(label_width.saturating_sub(crate::ui::display_width(label)));
                if focused && let Some(editor) = &drawer.editor {
                    let line = render_drawer_input_line(
                        &format!("{label}{pad}"),
                        editor,
                        &tr(strings::EXT_SECRET_PLACEHOLDER),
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
                        (tr(strings::EXT_SECRET_PENDING), theme.accent)
                    } else if secret.configured {
                        (tr(strings::STATE_CONFIGURED), theme.success)
                    } else {
                        (
                            tr(strings::STATE_MISSING),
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
                            format!(" [{}]", tr(strings::EXT_REQUIRED_MARKER)),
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
        meta.push(tr(strings::EXT_REQUIRED_MARKER));
    }
    if let Some(default) = &decl.default
        && !default.is_empty()
    {
        meta.push(t!(strings::EXT_DEFAULT_LABEL, value = default.as_str()).to_string());
    }
    if !decl.options.is_empty() {
        let joined = decl.options.join("|");
        meta.push(t!(strings::EXT_OPTIONS_LABEL, options = joined.as_str()).to_string());
    }
    if decl.min.is_some() || decl.max.is_some() {
        let min_text = decl.min.map_or_else(String::new, |v| v.to_string());
        let max_text = decl.max.map_or_else(String::new, |v| v.to_string());
        meta.push(
            t!(
                strings::EXT_RANGE_LABEL,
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
