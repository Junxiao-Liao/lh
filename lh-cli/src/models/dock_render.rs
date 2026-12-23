use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::Span,
};
use rust_i18n::t;

use super::{
    model_effort::ModelEffortPicker,
    panel_render::{render_effort_panel, render_model_list_panel},
    strings::{
        HINT_BACK_TO_MODELS, HINT_CANCEL, HINT_CHOOSE, HINT_INHERIT, HINT_MOVE, HINT_NEXT_EFFORT,
        HINT_SAVE, HINT_SCOPE, HINT_SELECT, HINT_SKIP_AUTO, SCOPE, SCOPE_GLOBAL, SCOPE_PROJECT,
        STEP_EFFORT, STEP_MODEL, TITLE,
    },
};
use crate::{
    theme::Theme,
    ui::{
        HitMap, HitTarget, KeyHint, ScrollbarState, ScrollbarZone, register_action_bar_keys,
        PinnedDockFrame, render_action_bar_with_hits, render_chip_group_with_hits,
        render_dock_with_pinned,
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
        t!(STEP_EFFORT).to_string()
    } else {
        t!(STEP_MODEL).to_string()
    };
    let title_left = vec![
        Span::styled(
            t!(TITLE).to_string(),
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
        lh_core::api::config::WriteScope::Project => 0,
        lh_core::api::config::WriteScope::Global => 1,
    };
    let scope_label = t!(SCOPE).to_string();
    let scope_project = t!(SCOPE_PROJECT).to_string();
    let scope_global = t!(SCOPE_GLOBAL).to_string();
    let chips = render_chip_group_with_hits(
        &scope_label,
        &[scope_project.as_str(), scope_global.as_str()],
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

    let choose_label = t!(HINT_CHOOSE).to_string();
    let save_label = t!(HINT_SAVE).to_string();
    let move_label = t!(HINT_MOVE).to_string();
    let skip_auto_label = t!(HINT_SKIP_AUTO).to_string();
    let inherit_label = t!(HINT_INHERIT).to_string();
    let next_effort_label = t!(HINT_NEXT_EFFORT).to_string();
    let select_label = t!(HINT_SELECT).to_string();
    let scope_hint_label = t!(HINT_SCOPE).to_string();
    let back_to_models_label = t!(HINT_BACK_TO_MODELS).to_string();
    let cancel_label = t!(HINT_CANCEL).to_string();
    let mut hints = Vec::new();
    if picker.in_effort_stage() {
        hints.push(KeyHint {
            key: "←→",
            label: &choose_label,
        });
        hints.push(KeyHint {
            key: "enter",
            label: &save_label,
        });
    } else {
        hints.push(KeyHint {
            key: "↑↓",
            label: &move_label,
        });
        let enter_label = if picker.is_skip_selected() {
            &skip_auto_label
        } else if picker.is_inherit_selected() {
            &inherit_label
        } else if picker.highlighted_supports_reasoning() {
            &next_effort_label
        } else {
            &select_label
        };
        hints.push(KeyHint {
            key: "enter",
            label: enter_label,
        });
    }
    hints.push(KeyHint {
        key: "ctrl+s",
        label: &scope_hint_label,
    });
    hints.push(KeyHint {
        key: "esc",
        label: if picker.in_effort_stage() {
            &back_to_models_label
        } else {
            &cancel_label
        },
    });

    let action_bar = render_action_bar_with_hits(&hints, width, theme);
    let bottom_line = action_bar.line.clone();
    let metrics = render_dock_with_pinned(
        frame,
        area,
        PinnedDockFrame {
            title_left: title_left.clone(),
            title_right: title_right.clone(),
            body: body_lines,
            pinned_footer: Vec::new(),
            bottom_line,
            scroll: 0,
            dragging_scrollbar: dragging_scrollbar == Some(ScrollbarZone::OverlayPrimary),
        },
        theme,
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
