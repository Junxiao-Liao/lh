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
        HitMap, HitTarget, KeyHint, PinnedDockFrame, ScrollbarState, ScrollbarZone,
        register_action_bar_keys, render_action_bar_with_hits, render_chip_group_with_hits,
        render_dock_with_pinned, render_scrollbar, title_row_right_start,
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
    frame: &mut Frame<'_>,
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
    let (title_left, title_right, chip_ranges) = dock_header(picker, theme);
    let middle_height = (area.height as usize).saturating_sub(4);
    let (body_lines, list_render, effort_render) =
        dock_body(picker, panel_width, middle_height, theme);

    let owned_hints = dock_hint_pairs(picker);
    let hints: Vec<KeyHint<'_>> = owned_hints
        .iter()
        .map(|(key, label)| KeyHint {
            key,
            label: label.as_str(),
        })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, width, theme);
    let metrics = render_dock_with_pinned(
        frame,
        area,
        PinnedDockFrame {
            title_left: title_left.clone(),
            title_right: title_right.clone(),
            body: body_lines,
            pinned_footer: Vec::new(),
            bottom_line: action_bar.line.clone(),
            scroll: 0,
            dragging_scrollbar: dragging_scrollbar == Some(ScrollbarZone::OverlayPrimary),
        },
        theme,
        hit_map,
    );
    hit_map.push_scroll_zone(metrics.body_area, crate::ui::ScrollZone::OverlayPrimary);
    if let Some(right_start) = title_row_right_start(&title_left, &title_right, width) {
        for (start, end, index) in chip_ranges {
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
        register_dock_list(
            frame,
            &DockListSpec {
                list,
                metrics: &metrics,
                panel_width,
                dragging: dragging_scrollbar == Some(ScrollbarZone::OverlayList),
            },
            hit_map,
            theme,
        );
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

type DockHeader = (
    Vec<Span<'static>>,
    Vec<Span<'static>>,
    Vec<(usize, usize, usize)>,
);
type EffortRenderData = (Vec<(usize, usize, usize)>, Option<(usize, usize)>);

fn dock_header(picker: &ModelEffortPicker, theme: &Theme) -> DockHeader {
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
    (title_left, chips.spans, chips.ranges)
}

fn dock_body(
    picker: &ModelEffortPicker,
    panel_width: usize,
    middle_height: usize,
    theme: &Theme,
) -> (
    Vec<ratatui::text::Line<'static>>,
    Option<super::panel_render::ModelListRender>,
    Option<EffortRenderData>,
) {
    if picker.in_effort_stage() {
        let (lines, hits, cursor) = render_effort_panel(picker, panel_width, true, theme);
        (lines, None, Some((hits, cursor)))
    } else {
        let roomy_budget = middle_height.saturating_sub(4).max(1);
        let list_budget = if picker.selection.len() <= roomy_budget {
            roomy_budget
        } else {
            middle_height.saturating_sub(5).max(1)
        };
        let list = render_model_list_panel(picker, panel_width, list_budget, true, theme);
        let lines = list.lines.clone();
        (lines, Some(list), None)
    }
}

fn dock_hint_pairs(picker: &ModelEffortPicker) -> Vec<(&'static str, String)> {
    let mut hints = Vec::new();
    if picker.in_effort_stage() {
        hints.push(("←→", t!(HINT_CHOOSE).to_string()));
        hints.push(("enter", t!(HINT_SAVE).to_string()));
    } else {
        hints.push(("↑↓", t!(HINT_MOVE).to_string()));
        let enter_label = if picker.is_skip_selected() {
            t!(HINT_SKIP_AUTO).to_string()
        } else if picker.is_inherit_selected() {
            t!(HINT_INHERIT).to_string()
        } else if picker.highlighted_supports_reasoning() {
            t!(HINT_NEXT_EFFORT).to_string()
        } else {
            t!(HINT_SELECT).to_string()
        };
        hints.push(("enter", enter_label));
    }
    hints.push(("ctrl+s", t!(HINT_SCOPE).to_string()));
    hints.push((
        "esc",
        if picker.in_effort_stage() {
            t!(HINT_BACK_TO_MODELS).to_string()
        } else {
            t!(HINT_CANCEL).to_string()
        },
    ));
    hints
}

struct DockListSpec<'a> {
    list: &'a super::panel_render::ModelListRender,
    metrics: &'a crate::ui::PinnedDockMetrics,
    panel_width: usize,
    dragging: bool,
}

fn register_dock_list(
    frame: &mut Frame<'_>,
    spec: &DockListSpec<'_>,
    hit_map: &mut HitMap,
    theme: &Theme,
) {
    let DockListSpec {
        list,
        metrics,
        panel_width,
        dragging,
    } = *spec;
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
            dragging,
        ) {
            hit_map.push_scrollbar(ScrollbarZone::OverlayList, scrollbar, visible_list_rows);
        }
    }
}
