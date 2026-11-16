//! `/login` and `/logout` rendering: the provider selection, the credential
//! prompt or the subscription URL, and a status message.

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    flow::{LoginFlow, LoginStage},
    strings::{ENTER_KEY, LOGIN_TITLE, LOGOUT_TITLE, SELECT_PROVIDER, SUBSCRIPTION_URL},
};
use crate::theme::Theme;

pub fn render(flow: &LoginFlow, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let title = if flow.logout { t!(LOGOUT_TITLE) } else { t!(LOGIN_TITLE) };
    lines.push(Line::from(Span::styled(
        title.to_string(),
        Style::default().fg(theme.accent).add_modifier(Modifier::BOLD),
    )));
    match &flow.stage {
        LoginStage::SelectProvider { selection, .. } => {
            lines.push(Line::from(Span::styled(
                t!(SELECT_PROVIDER).to_string(),
                Style::default().fg(theme.text_muted),
            )));
            let focused = selection.selected_position();
            for (position, (_, label)) in selection.visible().into_iter().enumerate() {
                lines.push(selection_line(label, position == focused, theme));
            }
        }
        LoginStage::EnterCredential { provider_id, editor } => {
            lines.push(Line::from(Span::styled(
                t!(ENTER_KEY, provider = provider_id.as_str()).to_string(),
                Style::default().fg(theme.text_muted),
            )));
            let masked = "*".repeat(editor.text().chars().count());
            lines.push(Line::from(Span::styled(
                format!("> {masked}"),
                Style::default().fg(theme.text),
            )));
        }
        LoginStage::Subscription { url, .. } => {
            lines.push(Line::from(Span::styled(
                t!(SUBSCRIPTION_URL).to_string(),
                Style::default().fg(theme.text_muted),
            )));
            for line in crate::transcript::wrap_line(url, width) {
                lines.push(Line::from(Span::styled(line, Style::default().fg(theme.accent))));
            }
        }
    }
    if let Some(message) = &flow.message {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(theme.warning),
        )));
    }
    lines
}

fn selection_line(label: &str, focused: bool, theme: &Theme) -> Line<'static> {
    let marker = if focused { "> " } else { "  " };
    let style = if focused {
        Style::default().fg(theme.accent).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    Line::from(Span::styled(format!("{marker}{label}"), style))
}