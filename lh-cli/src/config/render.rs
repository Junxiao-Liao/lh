use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    strings::{CHOICE_PROMPT, EDIT_PROMPT, EMPTY, GRANTS_VIEW, KEYS_VIEW},
    surface::{ConfigEdit, ConfigSurface, ConfigView},
};
use crate::{render::selection_lines_windowed, theme::Theme};

pub fn footer_hint(surface: &ConfigSurface) -> String {
    match &surface.edit {
        Some(ConfigEdit::NewKey { .. }) | Some(ConfigEdit::Value { .. }) => {
            format!(
                "enter save ({}) · ctrl+s switch scope · esc back",
                surface.target_scope.as_str()
            )
        }
        Some(ConfigEdit::Choice { .. }) => {
            format!(
                "type filter · up/down choose · enter save ({}) · esc back",
                surface.target_scope.as_str()
            )
        }
        Some(ConfigEdit::ConfirmRevoke(_)) => "enter confirm revoke · esc cancel".to_owned(),
        None => match surface.view {
            ConfigView::Keys => format!(
                "type filter · enter edit · ctrl+r reset · ctrl+s scope [{}] · tab grants · esc close",
                surface.target_scope.as_str()
            ),
            ConfigView::Grants => {
                "type filter · enter revoke · tab keys · esc close".to_owned()
            }
        },
    }
}

pub fn render(
    surface: &ConfigSurface,
    width: usize,
    list_budget: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let keys_style = if surface.view == ConfigView::Keys {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let grants_style = if surface.view == ConfigView::Grants {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    lines.push(Line::from(vec![
        Span::styled(t!(KEYS_VIEW).to_string(), keys_style),
        Span::styled("  │  ", Style::default().fg(theme.border)),
        Span::styled(t!(GRANTS_VIEW).to_string(), grants_style),
        Span::styled("    save scope: ", Style::default().fg(theme.text_faint)),
        Span::styled(
            surface.target_scope.as_str().to_owned(),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
    ]));

    if let Some(range) = &surface.sandbox_range {
        lines.push(Line::from(Span::styled(
            t!(super::strings::SANDBOX_RANGE).to_string(),
            Style::default()
                .fg(theme.text_muted)
                .add_modifier(Modifier::BOLD),
        )));
        for line in range {
            lines.push(Line::from(Span::styled(
                truncate(line, width),
                Style::default().fg(theme.text_faint),
            )));
        }
    }
    lines.push(Line::default());

    match &surface.edit {
        Some(ConfigEdit::NewKey { editor }) => {
            lines.push(Line::from(Span::styled(
                t!(super::strings::NEW_KEY_PROMPT).to_string(),
                Style::default().fg(theme.text_muted),
            )));
            lines.push(Line::from(vec![
                Span::styled("> ", Style::default().fg(theme.accent)),
                Span::styled(editor.text(), Style::default().fg(theme.text_strong)),
                Span::styled("_", Style::default().fg(theme.accent)),
            ]));
        }
        Some(ConfigEdit::Value { key, editor }) => {
            lines.push(Line::from(Span::styled(
                t!(EDIT_PROMPT, key = key.as_str()).to_string(),
                Style::default().fg(theme.text_muted),
            )));
            lines.push(Line::from(vec![
                Span::styled("> ", Style::default().fg(theme.accent)),
                Span::styled(editor.text(), Style::default().fg(theme.text_strong)),
                Span::styled("_", Style::default().fg(theme.accent)),
            ]));
        }
        Some(ConfigEdit::Choice { key, selection }) => {
            lines.push(Line::from(Span::styled(
                t!(CHOICE_PROMPT, key = key.as_str()).to_string(),
                Style::default().fg(theme.text_muted),
            )));
            if !selection.filter().is_empty() {
                lines.push(Line::from(Span::styled(
                    format!("filter: {}_", selection.filter()),
                    Style::default().fg(theme.text_strong),
                )));
            }
            lines.extend(selection_lines_windowed(selection, list_budget, theme));
        }
        Some(ConfigEdit::ConfirmRevoke(entry)) => {
            lines.push(Line::from(Span::styled(
                "Revoke this grant?",
                Style::default()
                    .fg(theme.warning)
                    .add_modifier(Modifier::BOLD),
            )));
            lines.push(Line::from(Span::styled(
                format!(
                    "  [{}] {}",
                    super::grants::scope_label(entry.scope),
                    entry.label
                ),
                Style::default().fg(theme.text_strong),
            )));
        }
        None => {
            let selection = match surface.view {
                ConfigView::Keys => &surface.key_selection,
                ConfigView::Grants => &surface.grant_selection,
            };
            if !selection.filter().is_empty() {
                lines.push(Line::from(Span::styled(
                    format!("filter: {}_", selection.filter()),
                    Style::default().fg(theme.text_strong),
                )));
            }
            if selection.is_empty() {
                lines.push(Line::from(Span::styled(
                    t!(EMPTY).to_string(),
                    Style::default().fg(theme.text_faint),
                )));
            } else {
                lines.extend(selection_lines_windowed(selection, list_budget, theme));
            }
        }
    }

    if let Some(message) = &surface.message {
        lines.push(Line::default());
        let color = if surface.message_is_error {
            theme.error
        } else {
            theme.success
        };
        lines.push(Line::from(Span::styled(
            truncate(message, width),
            Style::default().fg(color),
        )));
    }
    lines
}

fn truncate(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_owned();
    }
    let mut result: String = text.chars().take(width.saturating_sub(1)).collect();
    result.push('…');
    result
}
