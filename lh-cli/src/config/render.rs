use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::{
    external_agent_form::ExternalAgentStep,
    pages::{ConfigItem, ConfigItemAction, ConfigPageGroup, ConfigPageId, ConfigRoute, build_page_items},
    strings::EMPTY,
    surface::{ConfigEdit, ConfigPane, ConfigSurface},
};
use crate::{
    ui::viewport::{LineWindow, ViewportCursor, ViewportHit, draw_line_window},
    composer::Editor,
    models::{render_effort_panel, render_model_list_panel_at},
    selection::Selection,
    theme::Theme,
    transcript::display_width,
    ui::{
        Callout, CalloutTone, HitMap, HitTarget, KeyHint, KvRow, OverlayInputMetrics, PanelSpec,
        PanelTone, ScreenFrame, ScrollZone, ScrollbarZone, glyphs, render_action_bar_with_hits,
        render_callout, render_chip_group_with_hits, render_kv_row, render_screen_with_metrics,
        render_scrollbar, render_section_header_wide, render_split_panes, title_row_right_start, build_breadcrumb_spans, truncate_ellipsis,
    },
};

const RAIL_WIDTH: u16 = 24;

#[derive(Clone, Copy)]
struct ModelListViewport {
    start_line: usize,
    height: usize,
    total_items: usize,
    offset: usize,
    width: usize,
}

fn tr(key: &str) -> String {
    t!(key).to_string()
}

fn tr_replace(key: &str, replacements: &[(&str, String)]) -> String {
    let mut text = tr(key);
    for (token, value) in replacements {
        text = text.replace(token, value);
    }
    text
}

pub fn draw_config_screen(
    frame: &mut Frame,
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
        lh_core::WriteScope::Project => 0,
        lh_core::WriteScope::Global => 1,
    };
    let scope_label = tr(super::strings::ACTION_SCOPE);
    let scope_chips = render_chip_group_with_hits(
        &scope_label,
        &["[project]", "[global]"],
        scope_index,
        Some("ctrl+s"),
        theme,
    );
    let hint_pairs = build_action_hints(surface, is_split);
    let hints: Vec<KeyHint> = hint_pairs
        .iter()
        .map(|(key, label)| KeyHint {
            key,
            label: label.as_str(),
        })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, true, width, theme);
    let base = render_screen_with_metrics(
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
    );

    let title_spans = build_breadcrumb_spans(&breadcrumbs, theme);
    let scope_right_start = title_row_right_start(&title_spans, &scope_chips.spans, width);
    if let Some(right_start) = scope_right_start {
        register_scope_hits(area.x, base.title_row_y, &scope_chips.ranges, right_start, hit_map);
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
        _ => None,
    };
    match &surface.route {
        ConfigRoute::Hub if is_split => vec![
            "lh".to_owned(),
            "config".to_owned(),
            active_page.title().to_owned(),
        ],
        ConfigRoute::Hub => vec!["lh".to_owned(), "config".to_owned()],
        ConfigRoute::Page(page) => match slot_label {
            Some(slot) => vec![
                "lh".to_owned(),
                "config".to_owned(),
                page.title().to_owned(),
                slot.to_owned(),
            ],
            None => vec!["lh".to_owned(), "config".to_owned(), page.title().to_owned()],
        },
        ConfigRoute::Extension(name) => vec![
            "lh".to_owned(),
            "config".to_owned(),
            tr(super::strings::TITLE_EXTENSIONS),
            name.clone(),
        ],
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
    if let Some((start, end)) = action_bar.help_range {
        hit_map.push_target(
            Rect::new(area.x.saturating_add(start), row, end.saturating_sub(start), 1),
            HitTarget::HelpShortcut,
        );
    }
}

fn draw_split_content(
    frame: &mut Frame,
    area: Rect,
    surface: &ConfigSurface,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: Option<ScrollbarZone>,
) -> Option<OverlayInputMetrics> {
    let split = render_split_panes(
        frame,
        area,
        RAIL_WIDTH.min(area.width),
        surface.pane == ConfigPane::Rail,
        theme,
    );
    let rail_title = tr(super::strings::TITLE_CONFIG);
    let (rail_inner, _) = crate::ui::render_section_box(
        frame,
        split.left,
        &PanelSpec {
            title: Some(&rail_title),
            badge: None,
            focused: surface.pane == ConfigPane::Rail && surface.edit.is_none(),
            tone: PanelTone::Default,
            fill_bg: None,
        },
        false,
        theme,
    );
    let body_title = body_title(surface, true);
    let (body_inner, _) = crate::ui::render_section_box(
        frame,
        split.right,
        &PanelSpec {
            title: Some(&body_title),
            badge: None,
            focused: surface.pane == ConfigPane::Body || surface.edit.is_some(),
            tone: PanelTone::Default,
            fill_bg: None,
        },
        false,
        theme,
    );

    let rail_width = rail_inner.width as usize;
    let rail_window = build_rail_window(surface, rail_width.saturating_sub(1).max(1), theme);
    draw_line_window(
        frame,
        rail_inner,
        &rail_window,
        surface.rail_scroll,
        ScrollZone::ConfigRail,
        ScrollbarZone::ConfigRail,
        hit_map,
        dragging == Some(ScrollbarZone::ConfigRail),
        theme,
    );

    let body_width = body_inner.width as usize;
    let viewport_height = body_inner.height as usize;
    let (window, model_list) = if surface.edit.is_some() {
        build_edit_window(surface, body_width.saturating_sub(1).max(1), viewport_height, theme)
    } else if surface.route == ConfigRoute::Hub {
        let preview = build_page_items(surface.active_rail_page(), &surface.snapshot);
        let preview_selectable: Vec<usize> = preview
            .iter()
            .enumerate()
            .filter_map(|(index, item)| item.is_selectable().then_some(index))
            .collect();
        (
            build_items_window(
                &preview,
                &preview_selectable,
                None,
                false,
                body_width.saturating_sub(1).max(1),
                theme,
            ),
            None,
        )
    } else {
        (
            build_items_window(
                &surface.items,
                &surface.selectable_items,
                Some(surface.selection.selected_position()),
                surface.pane == ConfigPane::Body,
                body_width.saturating_sub(1).max(1),
                theme,
            ),
            None,
        )
    };
    let scroll = if surface.edit.is_some() {
        surface.editor_scroll
    } else {
        surface.body_scroll
    };
    let rendered = draw_line_window(
        frame,
        body_inner,
        &window,
        scroll,
        ScrollZone::ConfigBody,
        ScrollbarZone::ConfigBody,
        hit_map,
        dragging == Some(ScrollbarZone::ConfigBody),
        theme,
    );
    register_model_list_viewport(
        frame,
        body_inner,
        &rendered,
        model_list,
        hit_map,
        dragging == Some(ScrollbarZone::ConfigModelList),
        theme,
    );
    cursor_metrics(body_inner, &window, rendered.cursor_row)
}

fn draw_narrow_content(
    frame: &mut Frame,
    area: Rect,
    surface: &ConfigSurface,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: Option<ScrollbarZone>,
) -> Option<OverlayInputMetrics> {
    let title = body_title(surface, false);
    let (inner, _) = crate::ui::render_section_box(
        frame,
        area,
        &PanelSpec {
            title: Some(&title),
            badge: None,
            focused: true,
            tone: PanelTone::Default,
            fill_bg: None,
        },
        false,
        theme,
    );
    let width = inner.width as usize;
    let viewport_height = inner.height as usize;
    let (window, model_list) = if surface.edit.is_some() {
        build_edit_window(surface, width.saturating_sub(1).max(1), viewport_height, theme)
    } else {
        (
            build_items_window(
                &surface.items,
                &surface.selectable_items,
                Some(surface.selection.selected_position()),
                true,
                width.saturating_sub(1).max(1),
                theme,
            ),
            None,
        )
    };
    let scroll = if surface.edit.is_some() {
        surface.editor_scroll
    } else {
        surface.body_scroll
    };
    let rendered = draw_line_window(
        frame,
        inner,
        &window,
        scroll,
        ScrollZone::ConfigBody,
        ScrollbarZone::ConfigBody,
        hit_map,
        dragging == Some(ScrollbarZone::ConfigBody),
        theme,
    );
    register_model_list_viewport(
        frame,
        inner,
        &rendered,
        model_list,
        hit_map,
        dragging == Some(ScrollbarZone::ConfigModelList),
        theme,
    );
    cursor_metrics(inner, &window, rendered.cursor_row)
}

fn cursor_metrics(
    area: Rect,
    window: &LineWindow,
    cursor_row: Option<u16>,
) -> Option<OverlayInputMetrics> {
    let cursor = window.cursor?;
    let row = cursor_row?;
    Some(OverlayInputMetrics {
        row,
        start_col: area.x.saturating_add(2),
        inner_width: cursor.input_width,
        prefix_cols: cursor.prefix_cols,
        masked: false,
    })
}

fn register_model_list_viewport(
    frame: &mut Frame,
    area: Rect,
    rendered: &crate::ui::viewport::RenderedWindow,
    model_list: Option<ModelListViewport>,
    hit_map: &mut HitMap,
    dragging: bool,
    theme: &Theme,
) {
    let Some(model_list) = model_list else {
        return;
    };
    if model_list.total_items <= model_list.height || model_list.height == 0 {
        return;
    }
    let list_end = model_list.start_line.saturating_add(model_list.height);
    let viewport_end = rendered.offset.saturating_add(area.height as usize);
    let visible_start = model_list.start_line.max(rendered.offset);
    let visible_end = list_end.min(viewport_end);
    if visible_end <= visible_start {
        return;
    }
    let row = area.y.saturating_add(visible_start.saturating_sub(rendered.offset) as u16);
    let height = (visible_end - visible_start).min(u16::MAX as usize) as u16;
    let width = model_list.width.min(area.width as usize);
    if width < 3 {
        return;
    }
    let track_x = area.x.saturating_add(width.saturating_sub(2) as u16);
    let track = Rect::new(track_x, row, 1, height);
    if let Some(scrollbar) = render_scrollbar(
        frame,
        track,
        crate::ui::ScrollbarState {
            total_items: model_list.total_items,
            viewport_items: model_list.height,
            offset: model_list.offset,
        },
        theme,
        dragging,
    ) {
        hit_map.push_scrollbar(ScrollbarZone::ConfigModelList, scrollbar, model_list.height);
    }
    hit_map.push_scroll_zone(
        Rect::new(area.x, row, width.min(u16::MAX as usize) as u16, height),
        ScrollZone::ConfigModelList,
    );
}

fn body_title(surface: &ConfigSurface, is_split: bool) -> String {
    match &surface.route {
        ConfigRoute::Hub if is_split => surface.active_rail_page().title().to_owned(),
        ConfigRoute::Hub => tr(super::strings::TITLE_CONFIG),
        ConfigRoute::Page(page) => page.title().to_owned(),
        ConfigRoute::Extension(name) => tr_replace(super::strings::TITLE_EXTENSION_DETAIL, &[("{name}", name.clone())]),
    }
}

fn build_rail_window(surface: &ConfigSurface, width: usize, theme: &Theme) -> LineWindow {
    let mut lines = Vec::new();
    let mut hits = Vec::new();
    let mut follow_line = None;
    let selected_page = surface.active_rail_page();
    let rail_focused = surface.pane == ConfigPane::Rail && surface.edit.is_none();

    for (group_index, &group) in ConfigPageGroup::ALL.iter().enumerate() {
        if group_index > 0 {
            lines.push(Line::default());
        }
        lines.push(render_section_header_wide(&group.title(), width, theme));
        for &page in ConfigPageId::ALL {
            if page.group() != group {
                continue;
            }
            let page_index = ConfigPageId::ALL
                .iter()
                .position(|candidate| *candidate == page)
                .unwrap_or(0);
            let is_current = page == selected_page;
            if is_current {
                follow_line = Some(lines.len());
            }
            let gutter = if is_current {
                Span::styled(
                    glyphs::FOCUS_GUTTER,
                    Style::default()
                        .fg(if rail_focused { theme.accent } else { theme.text_muted })
                        .add_modifier(Modifier::BOLD),
                )
            } else {
                Span::raw(glyphs::EMPTY_GUTTER)
            };
            let style = if is_current {
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text_muted)
            };
            lines.push(Line::from(vec![
                gutter,
                Span::styled(
                    truncate_ellipsis(&page.title(), width.saturating_sub(2)),
                    style,
                ),
            ]));
            if surface.edit.is_none() {
                hits.push(ViewportHit {
                    line: lines.len() - 1,
                    start_col: 0,
                    end_col: width,
                    target: HitTarget::ConfigRailPage(page_index),
                });
            }
        }
    }
    LineWindow {
        lines,
        hits,
        cursor: None,
        follow_line,
    }
}

fn build_items_window(
    items: &[ConfigItem],
    selectable_items: &[usize],
    selected_position: Option<usize>,
    focus_rows: bool,
    width: usize,
    theme: &Theme,
) -> LineWindow {
    let label_width = items
        .iter()
        .filter(|item| !item.is_section_header())
        .map(|item| {
            display_width(item.prefix.as_deref().unwrap_or("")) + display_width(&item.label) + 2
        })
        .max()
        .unwrap_or(14)
        .clamp(14, 24);
    let content_width = width.saturating_sub(4).max(1);
    let selected_item_index = selected_position.and_then(|position| {
        selectable_items.get(position).copied()
    });

    let mut lines = Vec::new();
    let mut hits = Vec::new();
    let mut follow_line = None;
    let mut section_title: Option<String> = None;
    let mut section_lines: Vec<Line<'static>> = Vec::new();
    let mut section_hits: Vec<(usize, usize)> = Vec::new();
    let mut section_focus: Option<usize> = None;
    let mut saw_section = false;

    for (item_index, item) in items.iter().enumerate() {
        if item.is_section_header() {
            finish_section(
                &mut lines,
                &mut hits,
                &mut follow_line,
                section_title.take(),
                &mut section_lines,
                &mut section_hits,
                &mut section_focus,
                selectable_items,
                width,
                focus_rows,
                theme,
            );
            section_title = Some(item.label.clone());
            saw_section = true;
            continue;
        }
        let selection_position = selectable_items
            .iter()
            .position(|candidate| *candidate == item_index);
        let focused = focus_rows && selected_item_index == Some(item_index);
        if focused {
            section_focus = Some(section_lines.len());
        }
        let muted_value = matches!(
            item.value.as_str(),
            "(unset)" | "none" | "none found" | "none installed"
        ) || item.value.ends_with("off");
        let row = KvRow {
            label: &item.label,
            value: &item.value,
            meta: item.meta.as_deref().unwrap_or(""),
            inherited: item.inherited,
            focused,
            muted_value,
            prefix: item.prefix.as_deref(),
        };
        let mut line = render_kv_row(&row, label_width, content_width, theme);
        tint_toggle_value(&mut line, theme);
        if item.warning {
            tint_warning_meta(&mut line, theme);
        }
        if item.is_selectable()
            && let Some(position) = selection_position
        {
            section_hits.push((section_lines.len(), position));
        }
        section_lines.push(line);
    }
    finish_section(
        &mut lines,
        &mut hits,
        &mut follow_line,
        section_title.take(),
        &mut section_lines,
        &mut section_hits,
        &mut section_focus,
        selectable_items,
        width,
        focus_rows,
        theme,
    );

    if lines.is_empty() && !saw_section {
        lines.push(Line::from(Span::styled(
            format!("{}{}", glyphs::EMPTY_GUTTER, t!(EMPTY)),
            Style::default().fg(theme.text_faint),
        )));
    }
    LineWindow {
        lines,
        hits,
        cursor: None,
        follow_line,
    }
}

#[allow(clippy::too_many_arguments)]
fn finish_section(
    lines: &mut Vec<Line<'static>>,
    hits: &mut Vec<ViewportHit>,
    follow_line: &mut Option<usize>,
    title: Option<String>,
    section_lines: &mut Vec<Line<'static>>,
    section_hits: &mut Vec<(usize, usize)>,
    section_focus: &mut Option<usize>,
    selectable_items: &[usize],
    width: usize,
    focus_rows: bool,
    theme: &Theme,
) {
    if section_lines.is_empty() && title.is_none() {
        return;
    }
    if !lines.is_empty() {
        lines.push(Line::default());
    }
    let base = lines.len();
    let section_is_focused = focus_rows && section_focus.is_some();
    let boxed = crate::ui::box_lines(
        title.as_deref(),
        None,
        std::mem::take(section_lines),
        width,
        section_is_focused,
        PanelTone::Default,
        theme,
    );
    lines.extend(boxed);
    for (row, selection_position) in std::mem::take(section_hits) {
        if selectable_items.get(selection_position).is_some() {
            hits.push(ViewportHit {
                line: base + 1 + row,
                start_col: 0,
                end_col: width,
                target: HitTarget::ConfigBodyRow(selection_position),
            });
        }
    }
    if focus_rows
        && let Some(row) = section_focus.take()
    {
        *follow_line = Some(base + 1 + row);
    }
}

fn tint_toggle_value(line: &mut Line<'static>, theme: &Theme) {
    for span in &mut line.spans {
        let text = span.content.trim_start();
        if text.starts_with(glyphs::ON) {
            span.style = span.style.fg(theme.success);
        } else if text.starts_with(glyphs::OFF) {
            span.style = span.style.fg(theme.text_muted);
        }
    }
}

fn tint_warning_meta(line: &mut Line<'static>, theme: &Theme) {
    for span in &mut line.spans {
        if span.content.contains("not found") || span.content.contains("yolo") {
            span.style = span.style.fg(theme.warning);
        }
    }
}

fn build_edit_window(
    surface: &ConfigSurface,
    width: usize,
    viewport_height: usize,
    theme: &Theme,
) -> (LineWindow, Option<ModelListViewport>) {
    match &surface.edit {
        Some(ConfigEdit::ModelEffort(picker)) => {
            if picker.in_effort_stage() {
                let (effort_lines, effort_hits, effort_cursor) =
                    render_effort_panel(picker, width, true, theme);
                let hits = effort_hits
                    .into_iter()
                    .map(|(start, end, index)| ViewportHit {
                        line: 1,
                        start_col: start + 2,
                        end_col: end + 2,
                        target: HitTarget::ModelEffortOption(index),
                    })
                    .collect();
                let cursor = effort_cursor.map(|(line, prefix)| ViewportCursor {
                    line,
                    prefix_cols: prefix,
                    input_width: width.saturating_sub(4).max(1),
                });
                let follow_line = cursor.map(|cursor| cursor.line);
                return (
                    LineWindow {
                        lines: effort_lines,
                        hits,
                        cursor,
                        follow_line,
                    },
                    None,
                );
            }
            let list_budget = viewport_height.saturating_sub(5).max(4);
            let list = render_model_list_panel_at(
                picker,
                width,
                list_budget,
                true,
                theme,
                surface.model_list_scroll,
            );
            let list_viewport = ModelListViewport {
                start_line: list.list_start_line,
                height: list.list_height,
                total_items: list.total_items,
                offset: list.list_offset,
                width,
            };
            let row_hits = list.row_hits.clone();
            let hits: Vec<ViewportHit> = row_hits
                .iter()
                .copied()
                .map(|(line, position)| ViewportHit {
                    line,
                    start_col: 0,
                    end_col: width,
                    target: HitTarget::ModelRow(position),
                })
                .collect();
            let cursor = list.cursor.map(|(line, prefix)| ViewportCursor {
                line,
                prefix_cols: prefix,
                input_width: width.saturating_sub(4).max(1),
            });
            let follow_line = list
                .row_hits
                .iter()
                .find(|(_, position)| *position == picker.selection.selected_position())
                .map(|(line, _)| *line)
                .or_else(|| cursor.map(|cursor| cursor.line));
            (
                LineWindow {
                    lines: list.lines,
                    hits,
                    cursor,
                    follow_line,
                },
                Some(list_viewport),
            )
        }
        Some(ConfigEdit::NewKey { editor }) => {
            edit_input_window(
                &tr(super::strings::TITLE_SET_RAW_KEY),
                &t!(super::strings::NEW_KEY_PROMPT),
                &tr(super::strings::LABEL_KEY),
                editor,
                width,
                theme,
            )
        }
        Some(ConfigEdit::Value { key, label, editor }) => {
            edit_input_window(
                label,
                key,
                &tr(super::strings::LABEL_VALUE),
                editor,
                width,
                theme,
            )
        }
        Some(ConfigEdit::Choice {
            key,
            label,
            selection,
            filter_editor,
        }) => choice_window(key, label, selection, filter_editor, width, theme),
        Some(ConfigEdit::ExternalAgent(form)) => {
            let step_num = match form.step {
                ExternalAgentStep::Name => 1,
                ExternalAgentStep::Command => 2,
                ExternalAgentStep::Args => 3,
                ExternalAgentStep::Env => 4,
                ExternalAgentStep::Description => 5,
            };
            let prompt = match form.step {
                ExternalAgentStep::Name => tr(super::strings::PROMPT_EXTERNAL_NAME),
                ExternalAgentStep::Command => tr(super::strings::PROMPT_EXTERNAL_COMMAND),
                ExternalAgentStep::Args => tr(super::strings::PROMPT_EXTERNAL_ARGS),
                ExternalAgentStep::Env => tr(super::strings::PROMPT_EXTERNAL_ENV),
                ExternalAgentStep::Description => tr(super::strings::PROMPT_EXTERNAL_DESCRIPTION),
            };
            let title = tr(super::strings::TITLE_ADD_EXTERNAL).replace("{step}", &step_num.to_string());
            let (mut window, adjust) = edit_input_window(
                &title,
                &prompt,
                "value",
                form.active_editor(),
                width,
                theme,
            );
            if let Some(error) = &form.error {
                let insert_at = window.lines.len().saturating_sub(1);
                window.lines.insert(
                    insert_at,
                    Line::from(Span::styled(
                        format!("  {} {error}", glyphs::FAIL),
                        Style::default().fg(theme.error),
                    )),
                );
            }
            (window, adjust)
        }
        Some(ConfigEdit::ConfirmRevoke(entry)) => {
            let body = tr_replace(
                super::strings::CONFIRM_REVOKE_BODY,
                &[
                    ("{warn}", glyphs::WARN.to_owned()),
                    ("{scope}", super::grants::scope_label(entry.scope).to_owned()),
                    ("{label}", entry.label.clone()),
                ],
            );
            confirm_window(&tr(super::strings::TITLE_CONFIRM_REVOKE), &body, width, theme)
        }
        Some(ConfigEdit::ConfirmRemoveExternal { name }) => {
            let body = tr_replace(
                super::strings::CONFIRM_REMOVE_BODY,
                &[
                    ("{warn}", glyphs::WARN.to_owned()),
                    ("{name}", name.clone()),
                    ("{scope}", surface.target_scope.as_str().to_owned()),
                ],
            );
            confirm_window(&tr(super::strings::TITLE_CONFIRM_REMOVE), &body, width, theme)
        }
        None => (LineWindow::new(Vec::new()), None),
    }
}

fn edit_input_window(
    title: &str,
    prompt: &str,
    input_label: &str,
    editor: &Editor,
    width: usize,
    theme: &Theme,
) -> (LineWindow, Option<ModelListViewport>) {
    let content_width = width.saturating_sub(4).max(1);
    let mut content = vec![
        Line::from(Span::styled(
            prompt.to_owned(),
            Style::default().fg(theme.text_muted),
        )),
        Line::default(),
    ];
    let input_line = content.len();
    content.push(render_edit_field(input_label, editor, true, content_width, theme));
    let lines = crate::ui::box_lines(
        Some(title),
        None,
        content,
        width,
        true,
        PanelTone::Default,
        theme,
    );
    let base_prefix = 2 + input_label.len() + 2;
    let cursor = ViewportCursor {
        line: 1 + input_line,
        prefix_cols: base_prefix,
        input_width: content_width,
    };
    (
        LineWindow {
            lines,
            hits: Vec::new(),
            cursor: Some(cursor),
            follow_line: Some(cursor.line),
        },
        None,
    )
}

fn choice_window(
    key: &str,
    label: &str,
    selection: &Selection,
    filter_editor: &Editor,
    width: usize,
    theme: &Theme,
) -> (LineWindow, Option<ModelListViewport>) {
    let content_width = width.saturating_sub(4).max(1);
    let mut content = vec![
        Line::from(Span::styled(
            key.to_owned(),
            Style::default().fg(theme.text_faint),
        )),
        render_edit_field(&tr(super::strings::LABEL_FILTER), filter_editor, true, content_width, theme),
        Line::default(),
    ];
    let input_content_line = 1;
    let first_choice_line = content.len();
    let focused = selection.selected_position();
    let mut follow_content_line = None;
    let mut choice_hits = Vec::new();
    for (position, (_, choice)) in selection.visible().into_iter().enumerate() {
        let is_focused = position == focused;
        if is_focused {
            follow_content_line = Some(content.len());
        }
        let gutter = if is_focused {
            Span::styled(
                glyphs::FOCUS_GUTTER,
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::raw(glyphs::EMPTY_GUTTER)
        };
        let style = if is_focused {
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        content.push(Line::from(vec![
            gutter,
            Span::styled(choice.to_owned(), style),
        ]));
        choice_hits.push((content.len() - 1, position));
    }
    if selection.is_empty() {
        content.push(Line::from(Span::styled(
            format!(
                "{}{}",
                glyphs::EMPTY_GUTTER,
                tr_replace(
                    super::strings::CHOICE_EMPTY,
                    &[("{filter}", selection.filter().to_owned())],
                )
            ),
            Style::default().fg(theme.warning),
        )));
    }
    let lines = crate::ui::box_lines(
        Some(label),
        None,
        content,
        width,
        true,
        PanelTone::Default,
        theme,
    );
    let hits = choice_hits
        .into_iter()
        .filter(|(line, _)| *line >= first_choice_line)
        .map(|(line, position)| ViewportHit {
            line: 1 + line,
            start_col: 0,
            end_col: width,
            target: HitTarget::ConfigChoiceRow(position),
        })
        .collect();
    let cursor = ViewportCursor {
        line: 1 + input_content_line,
        prefix_cols: 2 + "filter".len() + 2,
        input_width: content_width,
    };
    (
        LineWindow {
            lines,
            hits,
            cursor: Some(cursor),
            follow_line: follow_content_line.map(|line| 1 + line),
        },
        None,
    )
}

fn confirm_window(
    title: &str,
    body: &str,
    width: usize,
    theme: &Theme,
) -> (LineWindow, Option<ModelListViewport>) {
    let lines = crate::ui::box_lines(
        Some(title),
        None,
        vec![Line::from(Span::styled(
            body.to_owned(),
            Style::default()
                .fg(theme.warning)
                .add_modifier(Modifier::BOLD),
        ))],
        width,
        true,
        PanelTone::Warning,
        theme,
    );
    (
        LineWindow {
            lines,
            hits: Vec::new(),
            cursor: None,
            follow_line: Some(0),
        },
        None,
    )
}

fn render_edit_field(
    label: &str,
    editor: &Editor,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let mut spans = vec![
        Span::raw(glyphs::EMPTY_GUTTER),
        Span::styled(
            format!("{label}  "),
            Style::default().fg(if focused {
                theme.text_muted
            } else {
                theme.text_faint
            }),
        ),
    ];

    if editor.is_empty() {
        if focused {
            spans.push(Span::styled(
                " ",
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::REVERSED),
            ));
        }
        let placeholder = match label {
            "filter" => tr(super::strings::PROMPT_FILTER),
            "key" => tr(super::strings::PROMPT_KEY),
            "value" => tr(super::strings::PROMPT_VALUE),
            _ => String::new(),
        };
        if !placeholder.is_empty() {
            spans.push(Span::styled(
                placeholder,
                Style::default().fg(theme.text_faint),
            ));
        }
        return Line::from(spans);
    }

    let text = editor.text();
    let chars: Vec<char> = text.chars().collect();
    let cursor = editor.cursor().1.min(chars.len());
    let prefix_cols = 2 + label.len() + 2;
    let max_body = width.saturating_sub(prefix_cols + 2).max(10);
    let view_start = cursor.saturating_sub(max_body.saturating_sub(1));
    let view_end = (view_start + max_body).min(chars.len());
    let local_cursor = cursor.saturating_sub(view_start);
    let visible = &chars[view_start..view_end];

    let before: String = visible[..local_cursor.min(visible.len())].iter().collect();
    let cursor_ch = visible.get(local_cursor).copied().unwrap_or(' ');
    let after: String = if local_cursor + 1 < visible.len() {
        visible[local_cursor + 1..].iter().collect()
    } else {
        String::new()
    };

    if !before.is_empty() {
        spans.push(Span::styled(before, Style::default().fg(theme.text_strong)));
    }
    if focused {
        spans.push(Span::styled(
            cursor_ch.to_string(),
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::REVERSED),
        ));
    } else if local_cursor < visible.len() {
        spans.push(Span::styled(
            cursor_ch.to_string(),
            Style::default().fg(theme.text),
        ));
    }
    if !after.is_empty() {
        spans.push(Span::styled(after, Style::default().fg(theme.text_strong)));
    }
    Line::from(spans)
}

fn build_callout(
    surface: &ConfigSurface,
    is_split: bool,
) -> Option<(CalloutTone, Option<String>, String)> {
    if let Some(message) = &surface.message {
        let tone = if surface.message_is_error {
            CalloutTone::Warning
        } else {
            CalloutTone::Info
        };
        return Some((tone, None, message.clone()));
    }
    match &surface.edit {
        Some(ConfigEdit::ModelEffort(picker)) => {
            return Some((
                CalloutTone::Info,
                None,
                picker.slot.description().to_owned(),
            ));
        }
        Some(ConfigEdit::ConfirmRevoke(_)) => {
            return Some((
                CalloutTone::Warning,
                None,
                tr(super::strings::PROMPT_CONFIRM_REVOKE),
            ));
        }
        Some(ConfigEdit::ConfirmRemoveExternal { .. }) => {
            return Some((
                CalloutTone::Warning,
                None,
                tr(super::strings::PROMPT_CONFIRM_REMOVE),
            ));
        }
        Some(_) => return None,
        None => {}
    }

    if is_split && surface.pane == ConfigPane::Rail {
        return Some((
            CalloutTone::Info,
            None,
            surface.active_rail_page().summary().to_owned(),
        ));
    }

    let selected = surface.selected_item()?;
    if selected.description.is_empty() {
        return None;
    }
    let mut body = selected.description.clone();
    if surface.route == ConfigRoute::Page(ConfigPageId::Approvals)
        && let Some(range) = &surface.snapshot.sandbox_range
        && !range.is_empty()
    {
        body.push_str(&tr_replace(
            super::strings::CALLOUT_SANDBOX,
            &[("{details}", range.join("; "))],
        ));
    }
    let tone = if selected.warning {
        CalloutTone::Warning
    } else {
        CalloutTone::Info
    };
    Some((tone, None, body))
}

fn build_action_hints(surface: &ConfigSurface, is_split: bool) -> Vec<(&'static str, String)> {
    match &surface.edit {
        Some(ConfigEdit::ModelEffort(picker)) => {
            if picker.in_effort_stage() {
                return vec![
                    ("←→/↑↓", tr(super::strings::ACTION_CHOOSE)),
                    ("enter", tr(super::strings::ACTION_SAVE)),
                    ("ctrl+s", tr(super::strings::ACTION_SCOPE)),
                    ("esc", tr(super::strings::ACTION_BACK_TO_MODELS)),
                ];
            }
            let enter_label = if picker.is_inherit_selected() {
                tr(super::strings::ACTION_INHERIT)
            } else if picker.highlighted_supports_reasoning() {
                tr(super::strings::ACTION_NEXT_EFFORT)
            } else {
                tr(super::strings::ACTION_SELECT)
            };
            vec![
                ("↑↓", tr(super::strings::ACTION_MOVE)),
                ("enter", enter_label),
                ("ctrl+s", tr(super::strings::ACTION_SCOPE)),
                ("esc", tr(super::strings::ACTION_BACK)),
            ]
        }
        Some(ConfigEdit::ConfirmRevoke(_)) | Some(ConfigEdit::ConfirmRemoveExternal { .. }) => {
            vec![
                ("enter", tr(super::strings::ACTION_CONFIRM)),
                ("esc", tr(super::strings::ACTION_CANCEL)),
            ]
        }
        Some(_) => vec![
            ("enter", tr(super::strings::ACTION_SAVE)),
            ("ctrl+s", tr(super::strings::ACTION_SCOPE)),
            ("esc", tr(super::strings::ACTION_BACK)),
        ],
        None => {
            if surface.pane == ConfigPane::Rail && is_split {
                return vec![
                    ("enter", tr(super::strings::ACTION_OPEN)),
                    ("esc", tr(super::strings::ACTION_CLOSE)),
                ];
            }

            let mut hints = Vec::new();
            if let Some(selected) = surface.selected_item() {
                if let Some(ConfigItemAction::ToggleAcpAgent { enabled, .. }) =
                    &selected.space_action
                {
                    let label = if *enabled {
                        tr(super::strings::ACTION_DISABLE)
                    } else {
                        tr(super::strings::ACTION_ENABLE)
                    };
                    hints.push(("space", label));
                    hints.push(("enter", tr(super::strings::ACTION_DETAILS)));
                } else {
                    let enter_label = match &selected.action {
                        ConfigItemAction::PickModelSlot(_) => {
                            if selected.inherited {
                                Some(tr(super::strings::ACTION_OVERRIDE))
                            } else {
                                Some(tr(super::strings::ACTION_CHANGE))
                            }
                        }
                        ConfigItemAction::ToggleBool { .. }
                        | ConfigItemAction::ToggleAcpAgent { .. }
                        | ConfigItemAction::ToggleToolInList { .. } => {
                            Some(tr(super::strings::ACTION_TOGGLE))
                        }
                        ConfigItemAction::OpenPage(_) | ConfigItemAction::OpenExtension(_) => {
                            Some(tr(super::strings::ACTION_OPEN))
                        }
                        ConfigItemAction::RevokeGrant(_) => {
                            Some(tr(super::strings::ACTION_REVOKE))
                        }
                        ConfigItemAction::RemoveExternalAgent { .. } => {
                            Some(tr(super::strings::ACTION_REMOVE))
                        }
                        ConfigItemAction::ConnectProvider
                        | ConfigItemAction::AddExternalAgent
                        | ConfigItemAction::AddCustomKey => Some(tr(super::strings::ACTION_ADD)),
                        ConfigItemAction::EditText { .. } | ConfigItemAction::PickChoice { .. } => {
                            Some(tr(super::strings::ACTION_EDIT))
                        }
                        ConfigItemAction::InfoOnly | ConfigItemAction::SectionHeader => None,
                    };
                    if let Some(label) = enter_label {
                        hints.push(("enter", label));
                    }
                }

                if selected.reset_key.is_some() {
                    let reset_label =
                        if matches!(selected.action, ConfigItemAction::PickModelSlot(_)) {
                            tr(super::strings::ACTION_INHERIT)
                        } else {
                            tr(super::strings::ACTION_RESET)
                        };
                    hints.push(("ctrl+r", reset_label));
                }
            }

            let esc_label = match &surface.route {
                ConfigRoute::Hub => tr(super::strings::ACTION_CLOSE),
                ConfigRoute::Page(page) if surface.onboarding_entry_page == Some(*page) => {
                    tr(super::strings::ACTION_CLOSE)
                }
                ConfigRoute::Page(_) if is_split && surface.pane == ConfigPane::Rail => {
                    tr(super::strings::ACTION_CLOSE)
                }
                ConfigRoute::Page(_) | ConfigRoute::Extension(_) => tr(super::strings::ACTION_BACK),
            };
            hints.push(("esc", esc_label));
            hints
        }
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
