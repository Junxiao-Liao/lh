use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    checklist::{entry_line, header, status_color},
    editor::PlanEditor,
};
use crate::{theme::Theme, transcript::wrap_line};

pub fn footer_hint(editor: &PlanEditor) -> String {
    if editor.edit.is_some() {
        "enter save item · esc cancel".to_owned()
    } else {
        "enter edit · space status · p priority · a add · d remove · esc close".to_owned()
    }
}

pub fn render(
    editor: &PlanEditor,
    width: usize,
    list_budget: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(Span::styled(
        header(&editor.entries),
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    ))];
    lines.push(Line::default());

    if editor.entries.is_empty() {
        lines.push(Line::from(Span::styled(
            "No plan items yet. Press `a` to add one.",
            Style::default().fg(theme.text_muted),
        )));
    } else {
        let len = editor.entries.len();
        let count = len.min(list_budget.max(4));
        let start = if len <= count {
            0
        } else {
            editor.selected.saturating_sub(count / 2).min(len - count)
        };
        let end = (start + count).min(len);
        for (index, entry) in editor.entries.iter().enumerate().take(end).skip(start) {
            let focused = index == editor.selected;
            if focused
                && let Some(edit) = &editor.edit
            {
                let wrapped = wrap_line(&edit.text(), width.saturating_sub(4).max(8));
                let last_idx = wrapped.len().saturating_sub(1);
                for (pos, line) in wrapped.into_iter().enumerate() {
                    let prefix = if pos == 0 { "› " } else { "  " };
                    let mut spans = vec![
                        Span::styled(prefix, Style::default().fg(theme.accent)),
                        Span::styled(line, Style::default().fg(theme.text_strong)),
                    ];
                    if pos == last_idx {
                        spans.push(Span::styled("_", Style::default().fg(theme.accent)));
                    }
                    lines.push(Line::from(spans));
                }
                continue;
            }
            let marker = if focused { "› " } else { "  " };
            let style = if focused {
                Style::default()
                    .fg(status_color(entry.status, theme))
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(status_color(entry.status, theme))
            };
            for (position, wrapped) in
                wrap_line(&entry_line(entry), width.saturating_sub(2).max(8))
                    .into_iter()
                    .enumerate()
            {
                let prefix = if position == 0 { marker } else { "  " };
                lines.push(Line::from(Span::styled(format!("{prefix}{wrapped}"), style)));
            }
        }
        if len > count {
            lines.push(Line::from(Span::styled(
                format!("  showing {}-{end} of {len}", start + 1),
                Style::default().fg(theme.text_faint),
            )));
        }
    }
    if let Some(message) = &editor.message {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(theme.warning),
        )));
    }
    lines
}
