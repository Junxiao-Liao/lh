use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    custom_provider::CustomProviderStep,
    flow::{LoginFlow, LoginStage},
    strings::{ENTER_KEY, SELECT_PROVIDER, SUBSCRIPTION_URL},
};
use crate::{
    composer::Editor,
    render::selection_lines_windowed,
    theme::Theme,
    ui::{Callout, CalloutTone, KeyHint, glyphs::FOCUS_GUTTER, render_callout},
};

pub fn action_hints(flow: &LoginFlow) -> Vec<KeyHint<'static>> {
    match &flow.stage {
        LoginStage::SelectProvider { .. } => {
            let enter_label = if flow.logout { "remove" } else { "select" };
            vec![
                KeyHint {
                    key: "enter",
                    label: enter_label,
                },
                KeyHint {
                    key: "esc",
                    label: "close",
                },
            ]
        }
        LoginStage::EnterCredential { .. } => vec![
            KeyHint {
                key: "enter",
                label: "save",
            },
            KeyHint {
                key: "esc",
                label: "back",
            },
        ],
        LoginStage::Subscription { .. } => vec![KeyHint {
            key: "esc",
            label: "back",
        }],
        LoginStage::CustomProvider(form) => match form.step {
            CustomProviderStep::ApiKey => vec![
                KeyHint {
                    key: "enter",
                    label: "save",
                },
                KeyHint {
                    key: "esc",
                    label: "back",
                },
            ],
            _ => vec![
                KeyHint {
                    key: "enter",
                    label: "next",
                },
                KeyHint {
                    key: "esc",
                    label: "back",
                },
            ],
        },
    }
}

pub fn footer_hint(flow: &LoginFlow) -> String {
    action_hints(flow)
        .into_iter()
        .map(|hint| format!("{} {}", hint.key, hint.label))
        .collect::<Vec<_>>()
        .join("   ")
}

pub fn render(
    flow: &LoginFlow,
    width: usize,
    list_budget: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Option<(usize, usize)>) {
    let mut lines = Vec::new();
    let mut input_line: Option<(usize, usize)> = None;
    match &flow.stage {
        LoginStage::SelectProvider {
            selection,
            choices,
            filter_editor,
        } => {
            lines.push(Line::from(Span::styled(
                t!(SELECT_PROVIDER).to_string(),
                Style::default().fg(theme.text_muted),
            )));
            input_line = Some((lines.len(), 8));
            lines.push(render_inline_field(
                "filter: ",
                filter_editor,
                false,
                width,
                theme,
            ));
            lines.push(Line::default());
            lines.extend(selection_lines_windowed(selection, list_budget, theme));
            if choices.is_empty() && !flow.logout {
                lines.push(Line::default());
                lines.extend(render_callout(
                    &Callout {
                        tone: CalloutTone::Info,
                        title: None,
                        body: "No providers installed yet. Pick '+ Add custom provider' above or run `lh install official`.",
                    },
                    width,
                    theme,
                ));
            }
        }
        LoginStage::EnterCredential {
            provider_id,
            editor,
        } => {
            lines.push(Line::from(Span::styled(
                t!(ENTER_KEY, provider = provider_id.as_str()).to_string(),
                Style::default().fg(theme.text_muted),
            )));
            lines.push(Line::default());
            input_line = Some((lines.len(), 2));
            lines.push(render_inline_field(
                FOCUS_GUTTER,
                editor,
                true,
                width,
                theme,
            ));
        }
        LoginStage::Subscription { url, .. } => {
            lines.push(Line::from(Span::styled(
                t!(SUBSCRIPTION_URL).to_string(),
                Style::default().fg(theme.text_muted),
            )));
            lines.push(Line::default());
            lines.push(Line::from(Span::styled(
                url.clone(),
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::UNDERLINED),
            )));
            lines.push(Line::default());
            lines.extend(render_callout(
                &Callout {
                    tone: CalloutTone::Info,
                    title: None,
                    body: "Complete sign-in in your browser; waiting for confirmation.",
                },
                width,
                theme,
            ));
        }
        LoginStage::CustomProvider(form) => {
            let step_num = match form.step {
                CustomProviderStep::Id => 1,
                CustomProviderStep::Format => 2,
                CustomProviderStep::BaseUrl => 3,
                CustomProviderStep::AuthKind => 4,
                CustomProviderStep::CatalogOrModels => 5,
                CustomProviderStep::ApiKey => 6,
            };
            lines.push(Line::from(vec![
                Span::styled(
                    format!("Add custom provider ({step_num} of 6)"),
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    "  ~/.local/share/lh/extensions/<id>/",
                    Style::default().fg(theme.text_faint),
                ),
            ]));
            lines.push(Line::default());
            match form.step {
                CustomProviderStep::Id => {
                    lines.push(Line::from(Span::styled(
                        "Provider ID (used in model references as <id>/<model>, e.g. deepseek, ollama, proxy):",
                        Style::default().fg(theme.text_muted),
                    )));
                    input_line = Some((lines.len(), 2));
                    lines.push(render_inline_field(
                        FOCUS_GUTTER,
                        &form.id,
                        false,
                        width,
                        theme,
                    ));
                }
                CustomProviderStep::Format => {
                    lines.push(Line::from(Span::styled(
                        "Choose the API wire format supported by this provider:",
                        Style::default().fg(theme.text_muted),
                    )));
                    lines.push(Line::default());
                    lines.extend(selection_lines_windowed(
                        &form.format_selection,
                        list_budget,
                        theme,
                    ));
                }
                CustomProviderStep::BaseUrl => {
                    lines.push(Line::from(Span::styled(
                        format!(
                            "Base URL for {} ({}) — e.g. https://api.deepseek.com/v1 or http://localhost:11434/v1:",
                            form.id.text(),
                            form.selected_format()
                        ),
                        Style::default().fg(theme.text_muted),
                    )));
                    input_line = Some((lines.len(), 2));
                    lines.push(render_inline_field(
                        FOCUS_GUTTER,
                        &form.base_url,
                        false,
                        width,
                        theme,
                    ));
                }
                CustomProviderStep::AuthKind => {
                    lines.push(Line::from(Span::styled(
                        "Authentication method:",
                        Style::default().fg(theme.text_muted),
                    )));
                    lines.push(Line::default());
                    lines.extend(selection_lines_windowed(
                        &form.auth_selection,
                        list_budget,
                        theme,
                    ));
                }
                CustomProviderStep::CatalogOrModels => {
                    lines.push(Line::from(Span::styled(
                        "Model discovery: enter a catalog URL (e.g. .../models) OR comma-separated model IDs:",
                        Style::default().fg(theme.text_muted),
                    )));
                    input_line = Some((lines.len(), 2));
                    lines.push(render_inline_field(
                        FOCUS_GUTTER,
                        &form.catalog_or_models,
                        false,
                        width,
                        theme,
                    ));
                }
                CustomProviderStep::ApiKey => {
                    lines.push(Line::from(Span::styled(
                        format!(
                            "API key for {} (optional — leave blank to use env var {}):",
                            form.id.text(),
                            super::custom_provider::default_env_var(&form.id.text())
                        ),
                        Style::default().fg(theme.text_muted),
                    )));
                    input_line = Some((lines.len(), 2));
                    lines.push(render_inline_field(
                        FOCUS_GUTTER,
                        &form.api_key,
                        true,
                        width,
                        theme,
                    ));
                }
            }
            if let Some(error) = &form.error {
                lines.push(Line::default());
                lines.push(Line::from(Span::styled(
                    error.clone(),
                    Style::default().fg(theme.error),
                )));
            }
        }
    }
    if let Some(message) = &flow.message {
        lines.push(Line::default());
        let color = if flow.message_is_error {
            theme.error
        } else {
            theme.success
        };
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(color),
        )));
    }
    (lines, input_line)
}

pub fn render_inline_field(
    prefix: &str,
    editor: &Editor,
    masked: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let text = editor.text();
    let chars: Vec<char> = text.chars().collect();
    let cursor = editor.cursor().1.min(chars.len());
    let display_chars: Vec<char> = if masked {
        vec!['•'; chars.len()]
    } else {
        chars
    };
    let max_body = width.saturating_sub(crate::transcript::display_width(prefix) + 14).max(10);
    let view_start = cursor.saturating_sub(max_body.saturating_sub(1));
    let view_end = (view_start + max_body).min(display_chars.len());
    let local_cursor = cursor.saturating_sub(view_start);
    let visible = &display_chars[view_start..view_end];

    let before: String = visible[..local_cursor.min(visible.len())].iter().collect();
    let cursor_ch = visible.get(local_cursor).copied().unwrap_or(' ');
    let after: String = if local_cursor + 1 < visible.len() {
        visible[local_cursor + 1..].iter().collect()
    } else {
        String::new()
    };

    let mut spans = vec![Span::styled(
        prefix.to_owned(),
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    )];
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
    if masked {
        spans.push(Span::styled(
            format!("  ({} chars)", display_chars.len()),
            Style::default().fg(theme.text_faint),
        ));
    }
    Line::from(spans)
}
