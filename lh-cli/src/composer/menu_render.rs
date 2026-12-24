use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};

use crate::{
    app::state::AppState,
    theme::Theme,
    ui::{
        HitMap, HitTarget, PanelSpec, PanelTone, ScrollZone, ScrollbarState, ScrollbarZone, glyphs,
        render_scrollbar, render_section_box,
        text::{display_width, truncate_ellipsis, wrap_line},
    },
};

use super::{Menu, MenuKind, strings};

struct MenuLayout {
    text_width: usize,
    show_inline_desc: bool,
    label_width: usize,
    desc_budget: usize,
}

struct MenuAreas {
    area: Rect,
    content: Rect,
    rows_area: Rect,
    scrollbar_area: Option<Rect>,
}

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
    let focused = menu.selection.selected_position();
    let layout = compute_menu_layout(menu.kind, width, &window);
    let mut detail_lines = build_detail_lines(menu.kind, &window, start, focused, &layout);
    let max_detail = (composer_area.y.saturating_sub(window.len() as u16 + 3) as usize).min(3);
    detail_lines.truncate(max_detail);
    let height = window.len() as u16 + detail_lines.len() as u16 + 3;
    if composer_area.y < height {
        return;
    }
    let area = Rect::new(composer_area.x, composer_area.y - height, width, height);
    let overflows = total > window.len();
    let Some((content, scrollbar_area)) =
        render_menu_frame(frame, menu.kind, area, overflows, &state.theme)
    else {
        return;
    };
    let lines = build_menu_rows(&window, start, focused, &layout, &state.theme);
    let rows_height = window.len().min(content.height.saturating_sub(1) as usize) as u16;
    let rows_area = Rect::new(content.x, content.y, content.width, rows_height);
    frame.render_widget(Paragraph::new(lines), rows_area);
    render_menu_detail(
        frame,
        content,
        rows_height,
        detail_lines,
        &state.theme,
        hit_map,
    );
    render_menu_hint(frame, menu.kind, content, &state.theme);
    let areas = MenuAreas {
        area,
        content,
        rows_area,
        scrollbar_area,
    };
    register_menu_hits(frame, &areas, (start, window.len(), total), state, hit_map);
}

fn compute_menu_layout(kind: MenuKind, width: u16, window: &[(usize, &str)]) -> MenuLayout {
    let content_width = width.saturating_sub(2) as usize;
    let text_width = content_width.saturating_sub(2).max(1);
    let show_inline_desc = kind == MenuKind::Commands && content_width >= 48;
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
    MenuLayout {
        text_width,
        show_inline_desc,
        label_width,
        desc_budget,
    }
}

fn build_detail_lines(
    kind: MenuKind,
    window: &[(usize, &str)],
    start: usize,
    focused: usize,
    layout: &MenuLayout,
) -> Vec<String> {
    window
        .iter()
        .enumerate()
        .find(|(offset, _)| start + *offset == focused)
        .and_then(|(_, (_, label))| {
            if kind == MenuKind::Commands {
                let description = command_completion_description(label);
                let label_clipped = display_width(label) > layout.label_width;
                let desc_clipped = description.as_deref().is_some_and(|desc| {
                    !layout.show_inline_desc || display_width(desc) > layout.desc_budget
                });
                if label_clipped || desc_clipped {
                    let full = match description {
                        Some(desc) if !desc.is_empty() => format!("{label} — {desc}"),
                        _ => (*label).to_owned(),
                    };
                    Some(wrap_line(&full, layout.text_width))
                } else {
                    None
                }
            } else if display_width(label) > layout.text_width {
                Some(wrap_line(label, layout.text_width))
            } else {
                None
            }
        })
        .unwrap_or_default()
}

fn render_menu_frame(
    frame: &mut Frame<'_>,
    kind: MenuKind,
    area: Rect,
    overflows: bool,
    theme: &Theme,
) -> Option<(Rect, Option<Rect>)> {
    let title_key = match kind {
        MenuKind::Commands => strings::COMMANDS_TITLE,
        MenuKind::Files => strings::FILES_TITLE,
    };
    let title = rust_i18n::t!(title_key).to_string();
    frame.render_widget(Clear, area);
    let (content, scrollbar_area) = render_section_box(
        frame,
        area,
        &PanelSpec {
            title: Some(&title),
            badge: None,
            focused: true,
            tone: PanelTone::Default,
            fill_bg: Some(theme.surface_raised),
        },
        overflows,
        theme,
    );
    if content.width == 0 || content.height == 0 {
        None
    } else {
        Some((content, scrollbar_area))
    }
}

fn build_menu_rows(
    window: &[(usize, &str)],
    start: usize,
    focused: usize,
    layout: &MenuLayout,
    theme: &Theme,
) -> Vec<Line<'static>> {
    window
        .iter()
        .enumerate()
        .map(|(offset, (_, label))| {
            let is_focused = start + offset == focused;
            let marker = if is_focused {
                glyphs::FOCUS_GUTTER
            } else {
                glyphs::EMPTY_GUTTER
            };
            let marker_style = if is_focused {
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text)
            };
            let label_style = if is_focused {
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text)
            };
            let mut spans = vec![Span::styled(marker, marker_style)];
            if layout.show_inline_desc {
                let fitted_label = truncate_ellipsis(label, layout.label_width);
                let label_columns = display_width(&fitted_label);
                spans.push(Span::styled(fitted_label, label_style));
                spans.push(Span::raw(
                    " ".repeat(layout.label_width.saturating_sub(label_columns) + 2),
                ));
                if let Some(description) = command_completion_description(label) {
                    spans.push(Span::styled(
                        truncate_ellipsis(&description, layout.desc_budget),
                        Style::default().fg(theme.text_faint),
                    ));
                }
            } else {
                spans.push(Span::styled(
                    truncate_ellipsis(label, layout.text_width),
                    label_style,
                ));
            }
            if is_focused && theme.row_focus_bg != Color::Reset {
                for span in &mut spans {
                    span.style = span.style.bg(theme.row_focus_bg);
                }
            }
            Line::from(spans)
        })
        .collect()
}

fn render_menu_detail(
    frame: &mut Frame<'_>,
    content: Rect,
    rows_height: u16,
    detail_lines: Vec<String>,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    let detail_height = detail_lines
        .len()
        .min(content.height.saturating_sub(rows_height + 1) as usize)
        as u16;
    if detail_height == 0 {
        return;
    }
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
                Style::default().fg(theme.text_muted),
            ))
        })
        .collect();
    frame.render_widget(Paragraph::new(rendered_detail), detail_area);
    hit_map.push_selection_region(detail_area);
}

fn render_menu_hint(frame: &mut Frame<'_>, kind: MenuKind, content: Rect, theme: &Theme) {
    let hint_key = match kind {
        MenuKind::Commands => "menu.completion_hint",
        MenuKind::Files => strings::FILE_COMPLETION_HINT,
    };
    let hint = rust_i18n::t!(hint_key).to_string();
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!("{}{}", glyphs::EMPTY_GUTTER, hint),
            Style::default().fg(theme.text_faint),
        ))),
        Rect::new(
            content.x,
            content.bottom().saturating_sub(1),
            content.width,
            1,
        ),
    );
}

fn register_menu_hits(
    frame: &mut Frame<'_>,
    areas: &MenuAreas,
    window_span: (usize, usize, usize),
    state: &AppState,
    hit_map: &mut HitMap,
) {
    let (start, window_len, total) = window_span;
    hit_map.push_selection_region(areas.area);
    hit_map.push_selection_region(areas.content);
    hit_map.push_selection_region(areas.rows_area);
    hit_map.push_selection_region(Rect::new(
        areas.content.x,
        areas.content.bottom().saturating_sub(1),
        areas.content.width,
        1,
    ));
    hit_map.push_scroll_zone(areas.area, ScrollZone::CompletionMenu);
    for row in 0..window_len {
        hit_map.push_target(
            Rect::new(
                areas.content.x,
                areas
                    .content
                    .y
                    .saturating_add(row.min(u16::MAX as usize) as u16),
                areas.content.width,
                1,
            ),
            HitTarget::CompletionItem(start + row),
        );
    }
    if total > window_len
        && let Some(scrollbar_area) = areas.scrollbar_area
    {
        let metrics = render_scrollbar(
            frame,
            scrollbar_area,
            ScrollbarState {
                total_items: total,
                viewport_items: window_len,
                offset: start,
            },
            &state.theme,
            state.active_scrollbar_drag == Some(ScrollbarZone::CompletionMenu),
        );
        if let Some(metrics) = metrics {
            hit_map.push_scrollbar(ScrollbarZone::CompletionMenu, metrics, window_len);
        }
    }
}

fn command_completion_description(label: &str) -> Option<String> {
    let name = label.strip_prefix('/')?.split_whitespace().next()?;
    crate::commands::find(name).map(|command| rust_i18n::t!(command.description_key).to_string())
}
