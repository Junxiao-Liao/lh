use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    app::state::{AppState, Toast, ToastKind},
    theme::Theme,
    transcript::display_width,
    ui::{
        HitMap, HitTarget, filled_style,
        glyphs::{FAIL, HAIRLINE, INFO, OK, WARN},
        text::wrap_line,
        truncate_ellipsis,
    },
};

const TOAST_MARK_WIDTH: usize = 3;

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

pub(super) fn draw_hint_on_hairline(frame: &mut Frame<'_>, area: Rect, theme: &Theme, hint: &str) {
    let text = format!(" {hint} ");
    let width = display_width(&text) as u16;
    if width + 2 > area.width {
        return;
    }
    let place = Rect {
        x: area.right() - width - 1,
        width,
        ..area
    };
    let hint = Span::styled(text, Style::default().fg(theme.text_muted));
    frame.render_widget(Paragraph::new(hint), place);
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
    let minimal = " ↓ ";
    (display_width(minimal) <= max_width).then(|| minimal.to_owned())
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
    let button_style = filled_style(theme);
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
    let button_style = filled_style(theme);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(label, button_style))),
        button_rect,
    );
    hit_map.push_target(button_rect, HitTarget::ScrollBottomButton);
}

fn toast_text_width(width: u16) -> usize {
    (width as usize).saturating_sub(TOAST_MARK_WIDTH + 1).max(1)
}

pub(super) fn toast_rows(text: &str, width: u16) -> u16 {
    wrapped_toast(text, toast_text_width(width)).len() as u16
}

fn wrapped_toast(text: &str, width: usize) -> Vec<String> {
    text.lines()
        .flat_map(|line| wrap_line(line, width))
        .collect()
}

fn toast_lines(text: &str, area: Rect) -> Vec<String> {
    let width = toast_text_width(area.width);
    let lines = wrapped_toast(text, width);
    let Some(rest) = lines.get((area.height as usize).saturating_sub(1)..) else {
        return lines;
    };
    let last = truncate_ellipsis(&rest.join(" "), width);
    let shown = lines.len() - rest.len();
    lines.into_iter().take(shown).chain([last]).collect()
}

pub(super) fn draw_toast(frame: &mut Frame<'_>, toast: &Toast, area: Rect, theme: &Theme) -> Rect {
    let (mark, color) = match toast.kind {
        ToastKind::Info => (INFO, theme.accent),
        ToastKind::Success => (OK, theme.success),
        ToastKind::Warning => (WARN, theme.warning),
        ToastKind::Error => (FAIL, theme.error),
    };
    let lines = toast_lines(&toast.text, area)
        .into_iter()
        .enumerate()
        .map(|(row, text)| {
            let mark = if row == 0 { mark } else { " " };
            Line::from(vec![
                Span::styled(
                    format!(" {mark} "),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                ),
                Span::styled(text, Style::default().fg(color)),
            ])
        })
        .collect::<Vec<_>>();
    let widest = lines.iter().map(Line::width).max().unwrap_or(0) + 1;
    frame.render_widget(Paragraph::new(lines), area);
    Rect {
        width: (widest as u16).min(area.width),
        ..area
    }
}
