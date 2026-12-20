use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::Span,
};

use super::{
    model_effort::ModelEffortPicker,
    panel_render::{render_effort_panel, render_model_list_panel},
};
use crate::{
    theme::Theme,
    ui::{
        HitMap, HitTarget, KeyHint, ScrollbarState, ScrollbarZone, register_action_bar_keys,
        render_action_bar_with_hits, render_chip_group_with_hits, render_dock_with_pinned,
        render_scrollbar, title_row_right_start,
    },
};

pub fn model_effort_dock_content_height(
    picker: &ModelEffortPicker,
    width: usize,
    theme: &Theme,
) -> usize {
    let panel_width = width.saturating_sub(1).max(1);
    if picker.in_effort_stage() {
        let (lines, _, _) = render_effort_panel(picker, panel_width, true, theme);
        return lines.len() + 4;
    }
    let list = render_model_list_panel(picker, panel_width, 8, true, theme);
    list.lines.len() + 4
}

pub fn render_model_effort_dock(
    frame: &mut Frame,
    area: Rect,
    picker: &ModelEffortPicker,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging_scrollbar: Option<ScrollbarZone>,
) -> Option<(u16, u16, usize)> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let width = area.width as usize;
    let panel_width = width.saturating_sub(1).max(1);
    let slot_name = picker.slot.label().to_ascii_lowercase();
    let step_name = if picker.in_effort_stage() {
        "step 2 of 2 · choose effort"
    } else {
        "step 1 of 2 · choose model"
    };
    let title_left = vec![
        Span::styled(
            "model",
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" · ", Style::default().fg(theme.text_faint)),
        Span::styled(slot_name, Style::default().fg(theme.text_muted)),
        Span::styled(" · ", Style::default().fg(theme.text_faint)),
        Span::styled(step_name, Style::default().fg(theme.text_muted)),
    ];
    let scope_idx = match picker.scope {
        lh_core::WriteScope::Project => 0,
        lh_core::WriteScope::Global => 1,
    };
    let chips = render_chip_group_with_hits(
        "scope",
        &["[project]", "[global]"],
        scope_idx,
        Some("ctrl+s"),
        theme,
    );
    let title_right = chips.spans;

    let middle_height = (area.height as usize).saturating_sub(4);
    let mut list_render = None;
    let mut effort_render = None;
    let body_lines = if picker.in_effort_stage() {
        let (lines, hits, cursor) = render_effort_panel(picker, panel_width, true, theme);
        effort_render = Some((hits, cursor));
        lines
    } else {
        let roomy_budget = middle_height.saturating_sub(4).max(1);
        let total_items = picker.selection.len();
        let list_budget = if total_items <= roomy_budget {
            roomy_budget
        } else {
            middle_height.saturating_sub(5).max(1)
        };
        let list = render_model_list_panel(picker, panel_width, list_budget, true, theme);
        let lines = list.lines.clone();
        list_render = Some(list);
        lines
    };

    let mut hints = Vec::new();
    if picker.in_effort_stage() {
        hints.push(KeyHint {
            key: "←→",
            label: "choose",
        });
        hints.push(KeyHint {
            key: "enter",
            label: "save",
        });
    } else {
        hints.push(KeyHint {
            key: "↑↓",
            label: "move",
        });
        let enter_label = if picker.is_inherit_selected() {
            "inherit"
        } else if picker.highlighted_supports_reasoning() {
            "next: effort"
        } else {
            "select"
        };
        hints.push(KeyHint {
            key: "enter",
            label: enter_label,
        });
    }
    if picker.auto_mode_skip {
        hints.push(KeyHint {
            key: "ctrl+k",
            label: "skip auto",
        });
    } else {
        hints.push(KeyHint {
            key: "ctrl+s",
            label: "scope",
        });
    }
    hints.push(KeyHint {
        key: "esc",
        label: if picker.in_effort_stage() {
            "back to models"
        } else {
            "cancel"
        },
    });

    let action_bar = render_action_bar_with_hits(&hints, false, width, theme);
    let bottom_line = action_bar.line.clone();
    let metrics = render_dock_with_pinned(
        frame,
        area,
        title_left.clone(),
        title_right.clone(),
        body_lines,
        Vec::new(),
        bottom_line,
        0,
        theme,
        dragging_scrollbar == Some(ScrollbarZone::OverlayPrimary),
        hit_map,
    );

    hit_map.push_scroll_zone(metrics.body_area, crate::ui::ScrollZone::OverlayPrimary);

    if let Some(right_start) = title_row_right_start(&title_left, &title_right, width) {
        for (start, end, index) in chips.ranges {
            hit_map.push_target(
                Rect::new(
                    area.x
                        .saturating_add(right_start.min(u16::MAX as usize) as u16)
                        .saturating_add(start as u16),
                    metrics.title_row_y,
                    end.saturating_sub(start).min(u16::MAX as usize) as u16,
                    1,
                ),
                HitTarget::ChipOption { group: 0, index },
            );
        }
    }

    if let Some(list) = &list_render {
        let visible_list_rows = list
            .list_height
            .min((metrics.body_area.height as usize).saturating_sub(list.list_start_line));
        let visible_row_end = list.list_start_line.saturating_add(visible_list_rows);
        if visible_list_rows > 0 {
            hit_map.push_scroll_zone(
                Rect::new(
                    metrics.body_area.x,
                    metrics
                        .body_area
                        .y
                        .saturating_add(list.list_start_line as u16),
                    metrics.body_area.width,
                    visible_list_rows as u16,
                ),
                crate::ui::ScrollZone::OverlayList,
            );
        }
        for (line_index, position) in &list.row_hits {
            if *line_index >= visible_row_end {
                continue;
            }
            hit_map.push_target(
                Rect::new(
                    metrics.body_area.x + 1,
                    metrics.body_area.y.saturating_add(*line_index as u16),
                    metrics.body_area.width.saturating_sub(2),
                    1,
                ),
                HitTarget::ModelRow(*position),
            );
        }

        if list.total_items > visible_list_rows && visible_list_rows > 0 {
            let track = Rect::new(
                metrics
                    .body_area
                    .x
                    .saturating_add(panel_width.min(u16::MAX as usize) as u16)
                    .saturating_sub(2),
                metrics
                    .body_area
                    .y
                    .saturating_add(list.list_start_line as u16),
                1,
                visible_list_rows as u16,
            );
            if let Some(scrollbar) = render_scrollbar(
                frame,
                track,
                ScrollbarState {
                    total_items: list.total_items,
                    viewport_items: visible_list_rows,
                    offset: list.list_offset,
                },
                theme,
                dragging_scrollbar == Some(ScrollbarZone::OverlayList),
            ) {
                hit_map.push_scrollbar(ScrollbarZone::OverlayList, scrollbar, visible_list_rows);
            }
        }
    }

    if let Some((effort_hits, effort_cursor)) = effort_render {
        for (start, end, index) in effort_hits {
            hit_map.push_target(
                Rect::new(
                    metrics.body_area.x.saturating_add(2 + start as u16),
                    metrics.body_area.y + 1,
                    end.saturating_sub(start).min(u16::MAX as usize) as u16,
                    1,
                ),
                HitTarget::ModelEffortOption(index),
            );
        }
        register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
        return effort_cursor.and_then(|(line_index, prefix_cols)| {
            (line_index < metrics.body_area.height as usize).then_some((
                metrics.body_area.y.saturating_add(line_index as u16),
                metrics.body_area.x + 2,
                prefix_cols,
            ))
        });
    }

    register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
    list_render.and_then(|list| {
        list.cursor.and_then(|(line_index, prefix_cols)| {
            (line_index < metrics.body_area.height as usize).then_some((
                metrics.body_area.y.saturating_add(line_index as u16),
                metrics.body_area.x + 2,
                prefix_cols,
            ))
        })
    })
}
