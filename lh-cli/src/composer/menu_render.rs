use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};

use crate::{
    app::state::AppState,
    ui::{
        HitMap, HitTarget, PanelSpec, PanelTone, ScrollZone, ScrollbarState, ScrollbarZone, glyphs,
        render_scrollbar, render_section_box,
        text::{display_width, truncate_ellipsis, wrap_line},
    },
};

use super::{Menu, MenuKind, strings};

pub fn draw_menu(
    frame: &mut Frame<'_>,
    menu: &Menu,
    composer_area: Rect,
    state: &AppState,
    hit_map: &mut HitMap,
) {
    let total = menu.selection.len();
    if total == 0 {
        return;
    }
    let frame_area = frame.area();
    let available_right = frame_area.right().saturating_sub(composer_area.x);
    let max_terminal_width = frame_area
        .width
        .saturating_sub(4)
        .max(composer_area.width.min(4));
    let width = available_right.min(max_terminal_width.max(composer_area.width));
    if width < 4 {
        return;
    }
    let content_width = width.saturating_sub(2) as usize;
    let text_width = content_width.saturating_sub(2).max(1);
    let focused = menu.selection.selected_position();
    let available_rows = composer_area.y.saturating_sub(3) as usize;
    let max_rows = available_rows.min(8);
    if max_rows == 0 {
        return;
    }
    let (start, window) = match menu.scroll_offset {
        Some(offset) => menu.selection.window_at(max_rows, offset),
        None => menu.selection.window(max_rows),
    };
    if window.is_empty() {
        return;
    }
    let show_inline_desc = menu.kind == MenuKind::Commands && content_width >= 48;
    let label_width = if show_inline_desc {
        window
            .iter()
            .map(|(_, label)| display_width(label))
            .max()
            .unwrap_or(12)
            .clamp(10, (text_width / 2).max(10))
    } else {
        text_width
    };
    let desc_budget = if show_inline_desc {
        text_width.saturating_sub(label_width + 2)
    } else {
        0
    };
    let mut detail_lines: Vec<String> = window
        .iter()
        .enumerate()
        .find(|(offset, _)| start + *offset == focused)
        .and_then(|(_, (_, label))| {
            if menu.kind == MenuKind::Commands {
                let description = command_completion_description(label);
                let label_clipped = display_width(label) > label_width;
                let desc_clipped = description
                    .as_deref()
                    .is_some_and(|desc| !show_inline_desc || display_width(desc) > desc_budget);
                if label_clipped || desc_clipped {
                    let full = match description {
                        Some(desc) if !desc.is_empty() => format!("{label} — {desc}"),
                        _ => (*label).to_owned(),
                    };
                    Some(wrap_line(&full, text_width))
                } else {
                    None
                }
            } else if display_width(label) > text_width {
                Some(wrap_line(label, text_width))
            } else {
                None
            }
        })
        .unwrap_or_default();
    let max_detail = composer_area.y.saturating_sub(window.len() as u16 + 3) as usize;
    let max_detail = max_detail.min(3);
    detail_lines.truncate(max_detail);
    let height = window.len() as u16 + detail_lines.len() as u16 + 3;
    if composer_area.y < height {
        return;
    }
    let area = Rect::new(composer_area.x, composer_area.y - height, width, height);
    let title_key = match menu.kind {
        MenuKind::Commands => strings::COMMANDS_TITLE,
        MenuKind::Files => strings::FILES_TITLE,
    };
    let title = rust_i18n::t!(title_key).to_string();
    let overflows = total > window.len();
    frame.render_widget(Clear, area);
    let (content, scrollbar_area) = render_section_box(
        frame,
        area,
        &PanelSpec {
            title: Some(&title),
            badge: None,
            focused: true,
            tone: PanelTone::Default,
            fill_bg: Some(state.theme.surface_raised),
        },
        overflows,
        &state.theme,
    );
    if content.width == 0 || content.height == 0 {
        return;
    }

    let lines: Vec<Line<'static>> = window
        .iter()
        .enumerate()
        .map(|(offset, (_, label))| {
            let absolute = start + offset;
            let is_focused = absolute == focused;
            let marker = if is_focused {
                glyphs::FOCUS_GUTTER
            } else {
                glyphs::EMPTY_GUTTER
            };
            let marker_style = if is_focused {
                Style::default()
                    .fg(state.theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(state.theme.text)
            };
            let label_style = if is_focused {
                Style::default()
                    .fg(state.theme.text_strong)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(state.theme.text)
            };
            let mut spans = vec![Span::styled(marker, marker_style)];
            if show_inline_desc {
                let fitted_label = truncate_ellipsis(label, label_width);
                let label_columns = display_width(&fitted_label);
                spans.push(Span::styled(fitted_label, label_style));
                spans.push(Span::raw(
                    " ".repeat(label_width.saturating_sub(label_columns) + 2),
                ));
                if let Some(description) = command_completion_description(label) {
                    spans.push(Span::styled(
                        truncate_ellipsis(&description, desc_budget),
                        Style::default().fg(state.theme.text_faint),
                    ));
                }
            } else {
                spans.push(Span::styled(
                    truncate_ellipsis(label, text_width),
                    label_style,
                ));
            }
            if is_focused && state.theme.row_focus_bg != Color::Reset {
                for span in &mut spans {
                    span.style = span.style.bg(state.theme.row_focus_bg);
                }
            }
            Line::from(spans)
        })
        .collect();
    let rows_height = window.len().min(content.height.saturating_sub(1) as usize) as u16;
    let rows_area = Rect::new(content.x, content.y, content.width, rows_height);
    frame.render_widget(Paragraph::new(lines), rows_area);
    let detail_height = detail_lines
        .len()
        .min(content.height.saturating_sub(rows_height + 1) as usize)
        as u16;
    if detail_height > 0 {
        let detail_area = Rect::new(
            content.x,
            content.y.saturating_add(rows_height),
            content.width,
            detail_height,
        );
        let rendered_detail: Vec<Line<'static>> = detail_lines
            .into_iter()
            .take(detail_height as usize)
            .map(|line| {
                Line::from(Span::styled(
                    format!("{}{}", glyphs::EMPTY_GUTTER, line),
                    Style::default().fg(state.theme.text_muted),
                ))
            })
            .collect();
        frame.render_widget(Paragraph::new(rendered_detail), detail_area);
        hit_map.push_selection_region(detail_area);
    }
    let hint_key = match menu.kind {
        MenuKind::Commands => "menu.completion_hint",
        MenuKind::Files => strings::FILE_COMPLETION_HINT,
    };
    let hint = rust_i18n::t!(hint_key).to_string();
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!("{}{}", glyphs::EMPTY_GUTTER, hint),
            Style::default().fg(state.theme.text_faint),
        ))),
        Rect::new(
            content.x,
            content.bottom().saturating_sub(1),
            content.width,
            1,
        ),
    );

    hit_map.push_selection_region(area);
    hit_map.push_selection_region(content);
    hit_map.push_selection_region(rows_area);
    hit_map.push_selection_region(Rect::new(
        content.x,
        content.bottom().saturating_sub(1),
        content.width,
        1,
    ));
    hit_map.push_scroll_zone(area, ScrollZone::CompletionMenu);
    for row in 0..window.len() {
        hit_map.push_target(
            Rect::new(
                content.x,
                content.y.saturating_add(row.min(u16::MAX as usize) as u16),
                content.width,
                1,
            ),
            HitTarget::CompletionItem(start + row),
        );
    }
    if overflows && let Some(scrollbar_area) = scrollbar_area {
        let metrics = render_scrollbar(
            frame,
            scrollbar_area,
            ScrollbarState {
                total_items: total,
                viewport_items: window.len(),
                offset: start,
            },
            &state.theme,
            state.active_scrollbar_drag == Some(ScrollbarZone::CompletionMenu),
        );
        if let Some(metrics) = metrics {
            hit_map.push_scrollbar(ScrollbarZone::CompletionMenu, metrics, window.len());
        }
    }
}

fn command_completion_description(label: &str) -> Option<String> {
    let name = label.strip_prefix('/')?.split_whitespace().next()?;
    crate::commands::find(name).map(|command| rust_i18n::t!(command.description_key).to_string())
}
