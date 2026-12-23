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
        glyphs::{FAIL, HAIRLINE, INFO, OK, WARN},
        truncate_ellipsis,
    },
};

pub(super) fn draw_header(frame: &mut Frame<'_>, state: &AppState, area: Rect) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let width = area.width as usize;
    let child_label = state.child_view_label();
    let title = if let Some(label) = &child_label {
        rust_i18n::t!(crate::strings::HEADER_SUBAGENT_BACK, label = label.as_str()).to_string()
    } else {
        state
            .active_session()
            .map_or("", |session| session.title.as_str())
            .to_owned()
    };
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
    let badges_width: usize = badges
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();

    let mut right_spans: Vec<Span<'static>> = Vec::new();
    let title = title.as_str();
    if !title.is_empty() {
        let reserved = left_width
            + 2
            + if badges_width > 0 {
                badges_width + 2
            } else {
                0
            };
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
    }

    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

pub(super) fn draw_hairline(frame: &mut Frame<'_>, area: Rect, theme: &Theme, focused: bool) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let color = if focused {
        theme.border_focus
    } else {
        theme.border
    };
    let line = Line::from(Span::styled(
        HAIRLINE.repeat(area.width as usize),
        Style::default().fg(color),
    ));
    frame.render_widget(Paragraph::new(line), area);
}

fn scroll_bottom_button_label(lines_below: usize, max_width: usize) -> Option<String> {
    if max_width == 0 {
        return None;
    }
    let full = format!(
        " ↓ {} ({lines_below}) ",
        rust_i18n::t!(crate::transcript::strings::JUMP_TO_BOTTOM)
    );
    if display_width(&full) <= max_width {
        return Some(full);
    }
    let compact = format!(" ↓ {lines_below} ");
    if display_width(&compact) <= max_width {
        return Some(compact);
    }
    let minimal = " ↓ ".to_owned();
    if display_width(&minimal) <= max_width {
        Some(minimal)
    } else {
        None
    }
}

pub(super) fn draw_composer_top_rule(
    frame: &mut Frame<'_>,
    area: Rect,
    theme: &Theme,
    focused: bool,
    lines_below: usize,
    hit_map: &mut HitMap,
) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    if lines_below == 0 {
        draw_hairline(frame, area, theme, focused);
        return;
    }
    let width = area.width as usize;
    let Some(label) = scroll_bottom_button_label(lines_below, width.saturating_sub(2)) else {
        draw_hairline(frame, area, theme, focused);
        return;
    };
    let border_color = if focused {
        theme.border_focus
    } else {
        theme.border
    };
    let border_style = Style::default().fg(border_color);
    let button_style = Style::default()
        .fg(theme.pill_active_fg)
        .bg(theme.pill_active_bg)
        .add_modifier(Modifier::BOLD);
    let label_width = display_width(&label);
    let right_margin = usize::from(width > label_width);
    let left_width = width.saturating_sub(label_width + right_margin);
    let mut spans = Vec::with_capacity(3);
    if left_width > 0 {
        spans.push(Span::styled(HAIRLINE.repeat(left_width), border_style));
    }
    spans.push(Span::styled(label, button_style));
    if right_margin > 0 {
        spans.push(Span::styled(HAIRLINE.repeat(right_margin), border_style));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
    hit_map.push_target(
        Rect::new(
            area.x.saturating_add(left_width as u16),
            area.y,
            label_width as u16,
            1,
        ),
        HitTarget::ScrollBottomButton,
    );
}

pub(super) fn draw_scroll_bottom_button_overlay(
    frame: &mut Frame<'_>,
    transcript_area: Rect,
    theme: &Theme,
    lines_below: usize,
    hit_map: &mut HitMap,
) {
    if lines_below == 0 || transcript_area.height == 0 || transcript_area.width <= 2 {
        return;
    }
    let usable_width = transcript_area.width.saturating_sub(1) as usize;
    let Some(label) = scroll_bottom_button_label(lines_below, usable_width) else {
        return;
    };
    let label_width = display_width(&label) as u16;
    let x = transcript_area
        .x
        .saturating_add(usable_width.saturating_sub(label_width as usize) as u16);
    let y = transcript_area
        .y
        .saturating_add(transcript_area.height.saturating_sub(1));
    let button_rect = Rect::new(x, y, label_width, 1);
    let button_style = Style::default()
        .fg(theme.pill_active_fg)
        .bg(theme.pill_active_bg)
        .add_modifier(Modifier::BOLD);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(label, button_style))),
        button_rect,
    );
    hit_map.push_target(button_rect, HitTarget::ScrollBottomButton);
}

pub(super) fn draw_toast(
    frame: &mut Frame<'_>,
    text: &str,
    kind: ToastKind,
    area: Rect,
    theme: &Theme,
) -> u16 {
    if area.height == 0 || area.width == 0 {
        return 0;
    }
    let (prefix, color) = match kind {
        ToastKind::Info => (format!("{INFO} "), theme.accent),
        ToastKind::Success => (format!("{OK} "), theme.success),
        ToastKind::Warning => (format!("{WARN} "), theme.warning),
        ToastKind::Error => (format!("{FAIL} "), theme.error),
    };
    let width = area.width as usize;
    let content_width = width.saturating_sub(2).max(1);
    let prefix_width = display_width(&prefix);
    let fitted = truncate_ellipsis(text, content_width.saturating_sub(prefix_width).max(1));
    let used_width = (2 + prefix_width + display_width(&fitted)).min(width);
    let line = Line::from(vec![
        Span::raw(" "),
        Span::styled(
            prefix,
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(fitted, Style::default().fg(color)),
    ]);
    frame.render_widget(Paragraph::new(line), area);
    used_width as u16
}
