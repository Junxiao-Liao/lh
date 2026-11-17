//! `/plan` overlay rendering: the checklist with a focus marker, the content
//! editor on the focused entry, a message line and the key hints.

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    checklist::{entry_line, header, status_color},
    editor::PlanEditor,
    strings::HINT,
};
use crate::{theme::Theme, transcript::wrap_line};

pub fn render(editor: &PlanEditor, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(Span::styled(
        header(&editor.entries),
        Style::default().fg(theme.accent).add_modifier(Modifier::BOLD),
    ))];
    for (index, entry) in editor.entries.iter().enumerate() {
        let focused = index == editor.selected;
        if focused
            && let Some(edit) = &editor.edit
        {
            lines.push(Line::from(Span::styled(
                format!("> {}", edit.text()),
                Style::default().fg(theme.accent),
            )));
            continue;
        }
        let marker = if focused { "> " } else { "  " };
        let style = Style::default().fg(status_color(entry.status, theme));
        for (position, wrapped) in wrap_line(&entry_line(entry), width.saturating_sub(2))
            .into_iter()
            .enumerate()
        {
            let prefix = if position == 0 { marker } else { "  " };
            lines.push(Line::from(Span::styled(format!("{prefix}{wrapped}"), style)));
        }
    }
    if let Some(message) = &editor.message {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(theme.warning),
        )));
    }
    lines.push(Line::from(Span::styled(
        t!(HINT).to_string(),
        Style::default().fg(theme.text_faint),
    )));
    lines
}