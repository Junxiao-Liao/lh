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
            "[copy mode]",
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
        if state.copy_mode {
            let start = width.saturating_sub(display_width("[copy mode]")) as u16;
            hit_map.push_target(
                Rect::new(
                    area.x.saturating_add(start),
                    area.y,
                    display_width("[copy mode]") as u16,
                    1,
                ),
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
    let tab_row = Rect::new(area.x, area.y, area.width, 1);
    let width = area.width as usize;
    let entries = state.tabs.entries();
    let active_index = state.tabs.active_index();
    let total = entries.len();
    let mut start_index = 0usize;
    if total > 1 && active_index > 0 {
        let estimated: usize = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let label = if entry.title.is_empty() {
                    short_session_label(&entry.id, index + 1)
                } else {
                    entry.title.clone()
                };
                display_width(&label).min(18) + 8
            })
            .sum();
        if estimated > width {
            start_index = active_index;
        }
    }

    let mut spans = Vec::new();
    let mut cursor = 0usize;
    let mut last_visible = start_index;
    for (visible_count, (index, entry)) in entries.iter().enumerate().skip(start_index).enumerate()
    {
        let active = index == active_index;
        let label = if entry.title.is_empty() {
            short_session_label(&entry.id, index + 1)
        } else {
            entry.title.clone()
        };
        let remaining_after = total.saturating_sub(index + 1) + start_index;
        let reserve_hidden = if remaining_after > 0 { 4 } else { 0 };
        let separator = if visible_count == 0 { 0 } else { 1 };
        let available = width.saturating_sub(cursor + separator + reserve_hidden + 6);
        if available < 4 && !(visible_count == 0 && active) {
            break;
        }
        let label_budget = if visible_count == 0 && active {
            width.saturating_sub(reserve_hidden + 6).max(1)
        } else {
            available.min(18)
        };
        let fitted = truncate_ellipsis(&label, label_budget);
        if fitted.is_empty() && width < 8 {
            break;
        }
        let label_width = display_width(&fitted).max(1);
        let close_width = if total > 1 { 4 } else { 0 };
        let item_width = label_width + 2 + close_width;
        let needed = separator + item_width;
        if cursor + needed + reserve_hidden > width && !(visible_count == 0 && active) {
            break;
        }
        if separator > 0 {
            spans.push(Span::raw(" "));
            cursor += 1;
        }
        let title_start = cursor;
        let active_style = Style::default()
            .fg(state.theme.pill_active_fg)
            .bg(state.theme.pill_active_bg)
            .add_modifier(Modifier::BOLD);
        let inactive_style = Style::default().fg(state.theme.text_muted);
        if active {
            spans.push(Span::styled(format!(" {fitted} "), active_style));
        } else {
            spans.push(Span::styled(format!(" {fitted} "), inactive_style));
        }
        cursor += label_width + 2;
        hit_map.push_target(
            Rect::new(
                area.x.saturating_add(title_start as u16),
                tab_row.y,
                (label_width + 2).min(width.saturating_sub(title_start)) as u16,
                1,
            ),
            HitTarget::Tab(index),
        );
        if total > 1 {
            let close_start = cursor;
            spans.push(Span::styled(
                "[×]",
                if active {
                    Style::default()
                        .fg(state.theme.pill_active_fg)
                        .bg(state.theme.pill_active_bg)
                } else {
                    Style::default().fg(state.theme.text_faint)
                },
            ));
            spans.push(Span::raw(" "));
            cursor += close_width;
            hit_map.push_target(
                Rect::new(
                    area.x.saturating_add(close_start as u16),
                    tab_row.y,
                    3.min(width.saturating_sub(close_start)) as u16,
                    1,
                ),
                HitTarget::TabClose(index),
            );
        }
        last_visible = index;
    }

    let hidden = start_index + total.saturating_sub(last_visible + 1);
    if hidden > 0 && cursor + 4 <= width {
        if cursor > 0 {
            spans.push(Span::raw(" "));
        }
        spans.push(Span::styled(
            format!("+{hidden}"),
            Style::default().fg(state.theme.text_faint),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), tab_row);
    if area.height > 1 {
        draw_hairline(
            frame,
            Rect::new(area.x, area.y + 1, area.width, 1),
            &state.theme,
            false,
        );
    }
}

pub fn draw_hairline(frame: &mut Frame, area: Rect, theme: &Theme, focused: bool) {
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

pub fn draw_composer_top_rule(
    frame: &mut Frame,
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

pub fn draw_scroll_bottom_button_overlay(
    frame: &mut Frame,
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

pub fn draw_toast(
    frame: &mut Frame,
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

fn short_session_label(id: &str, number: usize) -> String {
    let suffix = id.strip_prefix("s-").unwrap_or(id);
    if suffix.chars().count() > 6 {
        let tail: String = suffix
            .chars()
            .rev()
            .take(4)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        format!("#{number} ({tail})")
    } else {
        format!("#{number} ({suffix})")
    }
}
