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
    transcript::display_width,
    ui::{
        HitMap, HitTarget,
        glyphs::{FAIL, HAIRLINE, INFO, OK, ON, WARN},
        truncate_ellipsis,
    },
};

pub fn draw_header(frame: &mut Frame, state: &AppState, area: Rect, hit_map: &mut HitMap) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let width = area.width as usize;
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
    let left_width: usize = spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();

    let mut badges: Vec<Span<'static>> = Vec::new();
    if read_only {
        badges.push(Span::styled(
            "[read-only]",
            Style::default()
                .fg(state.theme.warning)
                .add_modifier(Modifier::BOLD),
        ));
    }
    if state.copy_mode {
        if !badges.is_empty() {
            badges.push(Span::raw("  "));
        }
        badges.push(Span::styled(
            "COPY MODE",
            Style::default()
                .fg(state.theme.warning)
                .add_modifier(Modifier::BOLD),
        ));
    }
    let badges_width: usize = badges
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();

    let mut right_spans: Vec<Span<'static>> = Vec::new();
    if !title.is_empty() {
        let reserved = left_width + 2 + if badges_width > 0 { badges_width + 2 } else { 0 };
        if width > reserved + 3 {
            let max_title = width - reserved;
            let fitted_title = truncate_ellipsis(title, max_title);
            if !fitted_title.is_empty() {
                right_spans.push(Span::styled(
                    fitted_title,
                    Style::default().fg(state.theme.text_muted),
                ));
            }
        }
    }
    if !badges.is_empty() {
        if !right_spans.is_empty() {
            right_spans.push(Span::raw("  "));
        }
        right_spans.extend(badges);
    }

    let right_width: usize = right_spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();
    if right_width > 0 && left_width + 2 + right_width <= width {
        let gap = width - left_width - right_width;
        spans.push(Span::raw(" ".repeat(gap)));
        spans.extend(right_spans);
        if state.copy_mode {
            let start = width.saturating_sub(display_width("COPY MODE")) as u16;
            hit_map.push_target(
                Rect::new(area.x.saturating_add(start), area.y, display_width("COPY MODE") as u16, 1),
                HitTarget::HeaderCopyMode,
            );
        }
    }

    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

pub fn draw_tabs(frame: &mut Frame, state: &AppState, area: Rect, hit_map: &mut HitMap) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let mut spans = Vec::new();
    let mut cursor = 0usize;
    for (index, entry) in state.tabs.entries().iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw("  "));
            cursor += 2;
        }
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
        let marker = if active {
            format!(" {ON} ")
        } else {
            "   ".to_owned()
        };
        let text = format!("{marker}{label}");
        let text_width = display_width(&text);
        hit_map.push_target(
            Rect::new(
                area.x.saturating_add(cursor as u16),
                area.y,
                text_width.min((area.width as usize).saturating_sub(cursor)) as u16,
                1,
            ),
            HitTarget::Tab(index),
        );
        cursor += text_width;
        spans.push(Span::styled(text, style));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

pub fn draw_hairline(frame: &mut Frame, area: Rect, theme: &Theme, focused: bool) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let color = if focused {
        theme.border
    } else {
        theme.text_faint
    };
    let line = Line::from(Span::styled(
        HAIRLINE.repeat(area.width as usize),
        Style::default().fg(color),
    ));
    frame.render_widget(Paragraph::new(line), area);
}

pub fn draw_toast(frame: &mut Frame, text: &str, kind: ToastKind, area: Rect, theme: &Theme) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let (prefix, color) = match kind {
        ToastKind::Info => (format!("{INFO} "), theme.accent),
        ToastKind::Success => (format!("{OK} "), theme.success),
        ToastKind::Warning => (format!("{WARN} "), theme.warning),
        ToastKind::Error => (format!("{FAIL} "), theme.error),
    };
    let line = Line::from(vec![
        Span::styled(
            prefix,
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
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
