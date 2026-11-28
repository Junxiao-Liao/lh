use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    flow::{LoginFlow, LoginStage},
    strings::{ENTER_KEY, SELECT_PROVIDER, SUBSCRIPTION_URL},
};
use crate::{render::selection_lines_windowed, theme::Theme};

pub fn footer_hint(flow: &LoginFlow) -> String {
    match &flow.stage {
        LoginStage::SelectProvider { .. } => {
            if flow.logout {
                "type to filter · up/down choose · enter remove · esc close".to_owned()
            } else {
                "type to filter · up/down choose · enter select · esc close".to_owned()
            }
        }
        LoginStage::EnterCredential { .. } => {
            "paste or type key · enter save · esc back".to_owned()
        }
        LoginStage::Subscription { .. } => "complete sign-in in browser · esc back".to_owned(),
    }
}

pub fn render(
    flow: &LoginFlow,
    width: usize,
    list_budget: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    match &flow.stage {
        LoginStage::SelectProvider { selection, choices } => {
            if choices.is_empty() {
                lines.push(Line::from(Span::styled(
                    "No provider extensions are installed.",
                    Style::default()
                        .fg(theme.warning)
                        .add_modifier(Modifier::BOLD),
                )));
                for wrapped in crate::transcript::wrap_line(
                    "Run `lh install official` to install OpenRouter, OpenAI, Anthropic, Gemini & web tools, or add a custom provider extension.",
                    width.max(20),
                ) {
                    lines.push(Line::from(Span::styled(
                        wrapped,
                        Style::default().fg(theme.text_muted),
                    )));
                }
            } else {
                lines.push(Line::from(Span::styled(
                    t!(SELECT_PROVIDER).to_string(),
                    Style::default().fg(theme.text_muted),
                )));
                if !selection.filter().is_empty() {
                    lines.push(Line::from(Span::styled(
                        format!("filter: {}_", selection.filter()),
                        Style::default().fg(theme.text_strong),
                    )));
                }
                lines.push(Line::default());
                lines.extend(selection_lines_windowed(selection, list_budget, theme));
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
            let count = editor.text().chars().count();
            let shown_dots = "•".repeat(count.min(width.saturating_sub(14).max(8)));
            lines.push(Line::from(vec![
                Span::styled(
                    "> ",
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(shown_dots, Style::default().fg(theme.text_strong)),
                Span::styled("_", Style::default().fg(theme.accent)),
                Span::styled(
                    format!("  ({count} chars)"),
                    Style::default().fg(theme.text_faint),
                ),
            ]));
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
            lines.push(Line::from(Span::styled(
                "Waiting for browser confirmation...",
                Style::default().fg(theme.text_faint),
            )));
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
    lines
}
