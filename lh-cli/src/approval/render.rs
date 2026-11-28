use lh_core::ExecutionLocation;
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::view::ApprovalView;
use crate::{theme::Theme, transcript::wrap_line};

pub fn render(view: &ApprovalView, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let width = width.max(16);
    let mut lines = Vec::new();

    for wrapped in wrap_line(&view.action_line, width) {
        lines.push(Line::from(Span::styled(
            wrapped,
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        )));
    }

    let loc_color = match view.location {
        ExecutionLocation::Sandbox => theme.success,
        ExecutionLocation::Host => theme.warning,
    };
    lines.push(Line::from(vec![
        Span::styled(
            view.location_line.clone(),
            Style::default().fg(loc_color).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ·  ", Style::default().fg(theme.text_faint)),
        Span::styled(
            view.reason_line.clone(),
            Style::default().fg(theme.text_muted),
        ),
    ]));

    if let Some(body) = &view.review_body {
        lines.push(Line::default());
        for raw_line in body.lines() {
            for wrapped in wrap_line(raw_line, width.saturating_sub(2).max(8)) {
                lines.push(Line::from(vec![
                    Span::styled("│ ", Style::default().fg(theme.border)),
                    Span::styled(wrapped, Style::default().fg(theme.text_muted)),
                ]));
            }
        }
    }

    lines.push(Line::default());

    let focused = view.selection.selected_position();
    for (position, (_, label)) in view.selection.visible().into_iter().enumerate() {
        let is_focused = position == focused;
        let marker = if is_focused { "› " } else { "  " };
        let style = if is_focused {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        lines.push(Line::from(Span::styled(format!("{marker}{label}"), style)));
    }
    lines
}
