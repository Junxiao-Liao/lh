//! `/config` rendering: the key or grant list, the value editor and the scope
//! selection, with a status message line.

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    strings::{CHOICE_PROMPT, EDIT_PROMPT, EMPTY, GRANTS_VIEW, KEYS_VIEW, SCOPE_PROMPT, TITLE},
    surface::{ConfigEdit, ConfigSurface, ConfigView},
};
use crate::theme::Theme;

pub fn render(surface: &ConfigSurface, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let view_label = match surface.view {
        ConfigView::Keys => t!(KEYS_VIEW),
        ConfigView::Grants => t!(GRANTS_VIEW),
    };
    lines.push(Line::from(Span::styled(
        format!("{} · {view_label}", t!(TITLE)),
        Style::default().fg(theme.accent).add_modifier(Modifier::BOLD),
    )));

    if let Some(range) = &surface.sandbox_range {
        lines.push(Line::from(Span::styled(
            t!(super::strings::SANDBOX_RANGE).to_string(),
            Style::default().fg(theme.text_muted).add_modifier(Modifier::BOLD),
        )));
        for line in range {
            lines.push(Line::from(Span::styled(
                truncate(line, width),
                Style::default().fg(theme.text_faint),
            )));
        }
    }

    match &surface.edit {
        Some(ConfigEdit::NewKey { editor }) => {
            lines.push(Line::from(Span::styled(
                t!(super::strings::NEW_KEY_PROMPT).to_string(),
                Style::default().fg(theme.text_muted),
            )));
            lines.push(Line::from(Span::styled(
                format!("> {}", editor.text()),
                Style::default().fg(theme.text),
            )));
        }
        Some(ConfigEdit::Value { key, editor }) => {
            lines.push(Line::from(Span::styled(
                t!(EDIT_PROMPT, key = key.as_str()).to_string(),
                Style::default().fg(theme.text_muted),
            )));
            lines.push(Line::from(Span::styled(
                format!("> {}", editor.text()),
                Style::default().fg(theme.text),
            )));
        }
        Some(ConfigEdit::Choice { key, selection }) => {
            lines.push(Line::from(Span::styled(
                t!(CHOICE_PROMPT, key = key.as_str()).to_string(),
                Style::default().fg(theme.text_muted),
            )));
            if !selection.filter().is_empty() {
                lines.push(Line::from(Span::styled(
                    format!("/ {}", selection.filter()),
                    Style::default().fg(theme.text_faint),
                )));
            }
            let focused = selection.selected_position();
            for (position, (_, label)) in selection.visible().into_iter().enumerate() {
                lines.push(selection_line(label, position == focused, theme));
            }
        }
        Some(ConfigEdit::Scope { key, selection, .. }) => {
            lines.push(Line::from(Span::styled(
                t!(SCOPE_PROMPT, key = key.as_str()).to_string(),
                Style::default().fg(theme.text_muted),
            )));
            let focused = selection.selected_position();
            for (position, (_, label)) in selection.visible().into_iter().enumerate() {
                lines.push(selection_line(label, position == focused, theme));
            }
        }
        None => {
            let (labels, focused) = match surface.view {
                ConfigView::Keys => {
                    let labels: Vec<String> = surface
                        .keys
                        .iter()
                        .map(|row| {
                            let source = row
                                .source
                                .map(|scope| scope.as_str())
                                .unwrap_or("default");
                            format!("{} = {} ({source})", row.name, row.value)
                        })
                        .collect();
                    (labels, surface.key_selection.selected_position())
                }
                ConfigView::Grants => {
                    let labels: Vec<String> = surface
                        .grants
                        .iter()
                        .map(|entry| {
                            format!(
                                "[{}] {}",
                                super::grants::scope_label(entry.scope),
                                entry.label
                            )
                        })
                        .collect();
                    (labels, surface.grant_selection.selected_position())
                }
            };
            if labels.is_empty() {
                lines.push(Line::from(Span::styled(
                    t!(EMPTY).to_string(),
                    Style::default().fg(theme.text_faint),
                )));
            }
            for (position, label) in labels.into_iter().enumerate() {
                lines.push(selection_line(&truncate(&label, width), position == focused, theme));
            }
        }
    }

    if let Some(message) = &surface.message {
        lines.push(Line::from(Span::styled(
            truncate(message, width),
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

fn truncate(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_owned();
    }
    let mut result: String = text.chars().take(width.saturating_sub(1)).collect();
    result.push('…');
    result
}