//! Approval modal rendering: a bordered box naming the exact action, where it
//! runs and the reason, with the scope selection focused on deny.

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::view::ApprovalView;
use crate::theme::Theme;

pub fn render(view: &ApprovalView, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let inner = width.saturating_sub(2);
    let border = Style::default().fg(theme.border_focus);
    let mut lines = Vec::new();
    let title = format!(" {} ", view.title);
    let mut top = String::from("╭");
    top.push_str(&title);
    while top.chars().count() < width.saturating_sub(1) {
        top.push('─');
    }
    top.push('╮');
    lines.push(Line::from(Span::styled(top, border)));

    for text in [&view.action_line, &view.location_line, &view.reason_line] {
        lines.push(box_line(text, inner, Style::default().fg(theme.text), theme));
    }
    if let Some(body) = &view.script_body {
        lines.push(box_line("", inner, Style::default(), theme));
        for line in body.lines() {
            lines.push(box_line(
                &format!("  {line}"),
                inner,
                Style::default().fg(theme.text_muted),
                theme,
            ));
        }
    }
    lines.push(box_line("", inner, Style::default(), theme));

    let focused = view.selection.selected_position();
    for (position, (_, label)) in view.selection.visible().into_iter().enumerate() {
        let is_focused = position == focused;
        let marker = if is_focused { "> " } else { "  " };
        let style = if is_focused {
            Style::default().fg(theme.accent).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        lines.push(box_line(&format!("{marker}{label}"), inner, style, theme));
    }

    let mut bottom = String::from("╰");
    while bottom.chars().count() < width.saturating_sub(1) {
        bottom.push('─');
    }
    bottom.push('╯');
    lines.push(Line::from(Span::styled(bottom, border)));
    lines
}

fn box_line(text: &str, inner: usize, style: Style, theme: &Theme) -> Line<'static> {
    let border = Style::default().fg(theme.border_focus);
    let truncated = truncate(text, inner.saturating_sub(2));
    let padding = inner.saturating_sub(truncated.chars().count() + 2);
    Line::from(vec![
        Span::styled("│ ", border),
        Span::styled(truncated, style),
        Span::styled(" ".repeat(padding), style),
        Span::styled(" │", border),
    ])
}

fn truncate(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_owned();
    }
    let mut result: String = text.chars().take(width.saturating_sub(1)).collect();
    result.push('…');
    result
}