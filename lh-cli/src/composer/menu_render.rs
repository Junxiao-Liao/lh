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
        text::{display_width, truncate_ellipsis},
    },
};

use super::{Menu, MenuKind, strings};

pub fn draw_menu(
    frame: &mut Frame,
    menu: &Menu,
    composer_area: Rect,
    state: &AppState,
    hit_map: &mut HitMap,
) {
    let total = menu.selection.len();
    if total == 0 {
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
    let width = composer_area.width.min(if menu.kind == MenuKind::Commands {
        76
    } else {
        64
    });
    if width < 4 {
        return;
    }
    let height = window.len() as u16 + 3;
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

    let focused = menu.selection.selected_position();
    let text_width = content.width.saturating_sub(2) as usize;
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
            if menu.kind == MenuKind::Commands && content.width >= 52 {
                let label_width = 24usize;
                let fitted_label = truncate_ellipsis(label, label_width);
                let label_columns = display_width(&fitted_label);
                spans.push(Span::styled(fitted_label, label_style));
                spans.push(Span::raw(
                    " ".repeat(label_width.saturating_sub(label_columns) + 2),
                ));
                if let Some(description) = command_completion_description(label) {
                    let remaining = text_width.saturating_sub(label_width + 2);
                    spans.push(Span::styled(
                        truncate_ellipsis(&description, remaining),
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
    let rows_area = Rect::new(
        content.x,
        content.y,
        content.width,
        content.height.saturating_sub(1),
    );
    frame.render_widget(Paragraph::new(lines), rows_area);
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
