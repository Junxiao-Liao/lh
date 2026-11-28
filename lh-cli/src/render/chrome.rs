use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    app::state::{AppState, ToastKind},
    theme::Theme,
};

pub fn draw_header(frame: &mut Frame, state: &AppState, area: Rect) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let title = state
        .tabs
        .entries()
        .get(state.tabs.active_index())
        .map(|entry| entry.title.as_str())
        .unwrap_or("");
    let read_only = state
        .active_session()
        .is_some_and(|session| session.read_only);

    let mut spans = vec![
        Span::styled(
            "lh",
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" · ", Style::default().fg(state.theme.text_faint)),
        Span::styled(
            state.workspace_name.clone(),
            Style::default()
                .fg(state.theme.text_strong)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    if !title.is_empty() {
        spans.push(Span::styled(" · ", Style::default().fg(state.theme.text_faint)));
        spans.push(Span::styled(
            title.to_owned(),
            Style::default().fg(state.theme.text_muted),
        ));
    }
    if read_only {
        spans.push(Span::styled("  ", Style::default()));
        spans.push(Span::styled(
            "[read-only]",
            Style::default()
                .fg(state.theme.warning)
                .add_modifier(Modifier::BOLD),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

pub fn draw_tabs(frame: &mut Frame, state: &AppState, area: Rect) {
    let mut spans = Vec::new();
    for (index, entry) in state.tabs.entries().iter().enumerate() {
        let active = index == state.tabs.active_index();
        let style = if active {
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(state.theme.text_muted)
        };
        let label = if entry.title.is_empty() {
            short_session_label(&entry.id, index + 1)
        } else {
            entry.title.clone()
        };
        let marker = if active { "● " } else { "  " };
        spans.push(Span::styled(format!(" {marker}{label} "), style));
        spans.push(Span::styled("│", Style::default().fg(state.theme.border)));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

pub fn draw_hairline(frame: &mut Frame, area: Rect, theme: &Theme, focused: bool) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let color = if focused { theme.border } else { theme.text_faint };
    let line = Line::from(Span::styled(
        "─".repeat(area.width as usize),
        Style::default().fg(color),
    ));
    frame.render_widget(Paragraph::new(line), area);
}

pub fn draw_toast(frame: &mut Frame, text: &str, kind: ToastKind, area: Rect, theme: &Theme) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let (prefix, color) = match kind {
        ToastKind::Info => ("· ", theme.accent),
        ToastKind::Success => ("✓ ", theme.success),
        ToastKind::Warning => ("! ", theme.warning),
        ToastKind::Error => ("✗ ", theme.error),
    };
    let line = Line::from(vec![
        Span::styled(prefix, Style::default().fg(color).add_modifier(Modifier::BOLD)),
        Span::styled(text.to_owned(), Style::default().fg(color)),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

fn short_session_label(id: &str, number: usize) -> String {
    let suffix = id.strip_prefix("s-").unwrap_or(id);
    if suffix.len() > 6 {
        format!("#{number} ({})", &suffix[suffix.len() - 4..])
    } else {
        format!("#{number} ({suffix})")
    }
}
