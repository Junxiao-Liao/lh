mod callout_hints;
mod panes;

use ratatui::{Frame, layout::Rect, widgets::Paragraph};

use self::{
    callout_hints::{build_action_hints, build_callout},
    panes::{draw_narrow_content, draw_split_content},
};
use crate::{
    config::{
        model::{ConfigEdit, ConfigRoute},
        strings,
        surface::ConfigSurface,
    },
    theme::Theme,
    ui::{
        Callout, HitMap, HitTarget, KeyHint, OverlayInputMetrics, ScreenFrame, ScrollbarZone,
        build_breadcrumb_spans, render_action_bar_with_hits, render_callout,
        render_chip_group_with_hits, render_screen_with_metrics_hits, title_row_right_start, tr,
    },
};

pub fn draw_config_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    surface: &ConfigSurface,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: Option<ScrollbarZone>,
) -> Option<OverlayInputMetrics> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let width = area.width as usize;
    let is_split = area.width >= 100;
    let breadcrumbs_owned = breadcrumbs(surface, is_split);
    let breadcrumbs: Vec<&str> = breadcrumbs_owned.iter().map(String::as_str).collect();
    let scope_index = match surface.target_scope {
        lh_core::api::config::WriteScope::Project => 0,
        lh_core::api::config::WriteScope::Global => 1,
    };
    let scope_label = tr(strings::ACTION_SCOPE);
    let scope_chips = render_chip_group_with_hits(
        &scope_label,
        &["[project]", "[global]"],
        scope_index,
        Some("ctrl+s"),
        theme,
    );
    let hint_pairs = build_action_hints(surface, is_split);
    let hints: Vec<KeyHint<'_>> = hint_pairs
        .iter()
        .map(|(key, label)| KeyHint {
            key,
            label: label.as_str(),
        })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, width, theme);
    let base = render_screen_with_metrics_hits(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &breadcrumbs,
            right_chips: scope_chips.spans.clone(),
            body: Vec::new(),
            callout: None,
            bottom_line: action_bar.line.clone(),
            scroll: 0,
        },
        theme,
        hit_map,
    );

    let title_spans = build_breadcrumb_spans(&breadcrumbs, theme);
    let scope_right_start = title_row_right_start(&title_spans, &scope_chips.spans, width);
    if let Some(right_start) = scope_right_start {
        register_scope_hits(
            area.x,
            base.title_row_y,
            &scope_chips.ranges,
            right_start,
            hit_map,
        );
    }
    if area.height >= 3 {
        register_action_hits(area, base.bottom_row_y, &action_bar, hit_map);
    }

    let mut content_area = base.body_area;
    if content_area.height == 0 {
        return None;
    }
    if let Some((tone, title, body)) = build_callout(surface, is_split) {
        let callout = Callout {
            tone,
            title: title.as_deref(),
            body: &body,
        };
        let lines = render_callout(&callout, width, theme);
        let height = lines.len().min(content_area.height as usize) as u16;
        frame.render_widget(
            Paragraph::new(lines),
            Rect::new(content_area.x, content_area.y, content_area.width, height),
        );
        let consumed = height.saturating_add(1).min(content_area.height);
        content_area = Rect::new(
            content_area.x,
            content_area.y.saturating_add(consumed),
            content_area.width,
            content_area.height.saturating_sub(consumed),
        );
    }
    if content_area.height < 3 {
        return None;
    }

    if is_split {
        draw_split_content(frame, content_area, surface, theme, hit_map, dragging)
    } else {
        draw_narrow_content(frame, content_area, surface, theme, hit_map, dragging)
    }
}

fn breadcrumbs(surface: &ConfigSurface, is_split: bool) -> Vec<String> {
    let active_page = surface.active_rail_page();
    let slot_label = match &surface.edit {
        Some(ConfigEdit::ModelEffort(picker)) => Some(picker.slot.label()),
        Some(ConfigEdit::ExtensionDrawer(drawer)) => Some(drawer.extension_name.clone()),
        _ => None,
    };
    match &surface.route {
        ConfigRoute::Hub if is_split => {
            vec![
                "lh".to_owned(),
                tr(strings::BREADCRUMB_CONFIG),
                active_page.title(),
            ]
        }
        ConfigRoute::Hub => vec!["lh".to_owned(), tr(strings::BREADCRUMB_CONFIG)],
        ConfigRoute::Page(page) => match slot_label {
            Some(slot) => vec![
                "lh".to_owned(),
                tr(strings::BREADCRUMB_CONFIG),
                page.title(),
                slot,
            ],
            None => vec![
                "lh".to_owned(),
                tr(strings::BREADCRUMB_CONFIG),
                page.title(),
            ],
        },
    }
}

fn register_scope_hits(
    area_x: u16,
    row: u16,
    ranges: &[(usize, usize, usize)],
    right_start: usize,
    hit_map: &mut HitMap,
) {
    for (start, end, index) in ranges {
        hit_map.push_target(
            Rect::new(
                area_x.saturating_add((right_start + start).min(u16::MAX as usize) as u16),
                row,
                end.saturating_sub(*start).min(u16::MAX as usize) as u16,
                1,
            ),
            HitTarget::ConfigScope(*index),
        );
    }
}

fn register_action_hits(
    area: Rect,
    row: u16,
    action_bar: &crate::ui::RenderedActionBar,
    hit_map: &mut HitMap,
) {
    for (start, end, index) in &action_bar.hint_ranges {
        hit_map.push_target(
            Rect::new(
                area.x.saturating_add(*start),
                row,
                end.saturating_sub(*start),
                1,
            ),
            HitTarget::ActionHint(*index),
        );
    }
}

pub fn config_hint_key(
    surface: &ConfigSurface,
    is_split: bool,
    index: usize,
) -> Option<&'static str> {
    build_action_hints(surface, is_split)
        .get(index)
        .map(|hint| hint.0)
}
