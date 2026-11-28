use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    checklist::{entry_line, header, status_color},
    editor::PlanEditor,
};
use crate::{login::render_inline_field, theme::Theme, transcript::wrap_line};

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
) -> (Vec<Line<'static>>, Option<(usize, usize)>) {
    let mut lines = vec![Line::from(vec![
        Span::styled(
            header(&editor.entries),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  [in system prompt]", Style::default().fg(theme.text_faint)),
    ])];
    lines.push(Line::default());
    let mut input_line = None;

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
                input_line = Some((lines.len(), 2));
                lines.push(render_inline_field("› ", edit, false, width, theme));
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
    (lines, input_line)
}
