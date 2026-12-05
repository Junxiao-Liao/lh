use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{
    catalog::{OnboardingStatus, onboarding_description_lines, row_lines_for_step},
    step_render::render_step_content,
    steps::{OnboardingFlow, OnboardingStep, SetupFocus, StepStatus},
};
use crate::{
    models::{render_effort_panel, render_model_list_panel},
    theme::Theme,
    ui::{
        HitMap, HitTarget, KeyHint, KvRow, PanelSpec, PanelTone, ScreenFrame, ScreenRenderMetrics,
        ScrollZone, ScrollbarState, ScrollbarZone, StatusBannerTone, box_lines, display_width,
        glyphs, register_action_bar_keys, render_action_bar_with_hits, render_chip_group_with_hits,
        render_kv_row, render_screen_with_metrics, render_scrollbar, render_section_box,
        render_status_banner, tr,
    },
};

fn subpage_hint_pairs(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
) -> Vec<(&'static str, String)> {
    let back = tr(super::strings::HINT_BACK);
    let scope = tr(super::strings::HINT_SCOPE);
    match flow.current {
        OnboardingStep::Provider => vec![
            ("↑↓", tr(super::strings::HINT_MOVE)),
            ("enter", tr(super::strings::HINT_OPEN)),
            ("ctrl+s", scope),
            ("esc", back),
        ],
        OnboardingStep::Model => {
            let mut enter_label = tr(super::strings::HINT_OPEN);
            let mut esc_label = back.clone();
            if let Some(picker) = &flow.model_picker {
                if picker.in_effort_stage() {
                    enter_label = tr(super::strings::HINT_SAVE);
                    esc_label = tr(super::strings::HINT_BACK);
                } else if picker.is_inherit_selected() {
                    enter_label = tr(super::strings::HINT_INHERIT);
                } else if picker.highlighted_supports_reasoning() {
                    enter_label = tr(super::strings::HINT_NEXT_EFFORT);
                } else {
                    enter_label = tr(super::strings::HINT_SELECT_MODEL);
                }
            }
            vec![
                ("↑↓", tr(super::strings::HINT_MOVE)),
                ("enter", enter_label),
                ("ctrl+s", scope),
                ("esc", esc_label),
            ]
        }
        OnboardingStep::Permissions | OnboardingStep::Editing => vec![
            ("↑↓", tr(super::strings::HINT_MOVE)),
            ("enter", tr(super::strings::HINT_SAVE)),
            ("ctrl+s", scope),
            ("esc", back),
        ],
        OnboardingStep::Subagents => {
            let has_backend = status.acp_agents.iter().any(|agent| agent.enabled);
            let add_row = if has_backend {
                2 + status.acp_agents.len()
            } else {
                1 + status.acp_agents.len()
            };
            let mut hints = vec![("↑↓", tr(super::strings::HINT_MOVE))];
            if flow.content_index == add_row {
                hints.push(("enter", tr(super::strings::HINT_OPEN)));
            } else if flow.content_index == 1 && has_backend {
                hints.push(("←→", tr(super::strings::HINT_RUNNER)));
            } else {
                hints.push(("space", tr(super::strings::HINT_TOGGLE)));
            }
            hints.push(("ctrl+s", scope));
            hints.push(("esc", back));
            hints
        }
        OnboardingStep::Extensions => vec![("esc", back)],
    }
}

pub fn draw_onboarding_screen(
    frame: &mut Frame,
    area: Rect,
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging_scrollbar: Option<ScrollbarZone>,
) -> (Option<(u16, u16, usize, usize)>, ScreenRenderMetrics) {
    let empty_metrics = ScreenRenderMetrics {
        body_area: Rect::new(area.x, area.y, 0, 0),
        scrollbar: None,
        title_row_y: area.y,
        bottom_row_y: area.y,
    };
    if area.width == 0 || area.height == 0 {
        return (None, empty_metrics);
    }
    if flow.in_hub {
        return draw_setup_hub(frame, area, flow, status, theme, hit_map);
    }

    let width = area.width as usize;
    let hint_pairs = subpage_hint_pairs(flow, status);
    let hints = hint_pairs
        .iter()
        .map(|(key, label)| KeyHint { key, label })
        .collect::<Vec<_>>();
    let action_bar = render_action_bar_with_hits(&hints, false, width, theme);
    let breadcrumbs: Vec<&str> = vec!["lh", "setup"];
    let base = render_screen_with_metrics(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &breadcrumbs,
            right_chips: Vec::new(),
            body: Vec::new(),
            callout: None,
            bottom_line: action_bar.line.clone(),
            scroll: 0,
        },
        theme,
    );
    register_action_bar_keys(area, base.bottom_row_y, &action_bar, &hints, hit_map);

    draw_step_progress(frame, area, flow, theme, hit_map);

    let middle = base.body_area;
    if middle.height < 5 {
        return (None, base);
    }

    let description_lines = onboarding_description_lines(flow.current, width);
    let header_height = 2 + description_lines.len();
    draw_page_header(
        frame,
        Rect::new(middle.x, middle.y, middle.width, header_height as u16),
        flow,
        &description_lines,
        theme,
        hit_map,
    );

    let mut cursor_y = middle.y.saturating_add(header_height as u16);
    if flow.confirm_quit {
        let title = rust_i18n::t!(super::strings::QUIT_TITLE).to_string();
        let body = rust_i18n::t!(super::strings::QUIT_BODY).to_string();
        let lines = box_lines(
            Some(&title),
            None,
            vec![Line::from(Span::styled(
                body,
                Style::default().fg(theme.text),
            ))],
            width,
            false,
            PanelTone::Warning,
            theme,
        );
        let height = lines.len().min(middle.height as usize) as u16;
        frame.render_widget(
            Paragraph::new(lines),
            Rect::new(middle.x, cursor_y, middle.width, height),
        );
        cursor_y = cursor_y.saturating_add(height);
    }
    if let Some((message, is_error)) = &flow.status_message {
        let glyph = if *is_error { glyphs::OFF } else { glyphs::ON };
        let color = if *is_error {
            theme.error
        } else {
            theme.success
        };
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::raw(glyphs::EMPTY_GUTTER),
                Span::styled(format!("{glyph} {message}"), Style::default().fg(color)),
            ])),
            Rect::new(middle.x, cursor_y, middle.width, 1),
        );
        cursor_y = cursor_y.saturating_add(1);
    }

    let card_y = cursor_y;
    let card_height = middle
        .y
        .saturating_add(middle.height)
        .saturating_sub(card_y);
    if card_height < 3 {
        return (None, base);
    }
    let card_area = Rect::new(middle.x, card_y, middle.width, card_height);
    let (content_area, scrollbar_area) = render_section_box(
        frame,
        card_area,
        &PanelSpec {
            title: None,
            badge: None,
            focused: flow.focus == SetupFocus::Content,
            tone: PanelTone::Default,
            fill_bg: (flow.focus == SetupFocus::Content).then_some(theme.surface_raised),
        },
        true,
        theme,
    );

    let content_width = content_area.width as usize;
    let viewport = content_area.height as usize;
    let content_focused = flow.focus == SetupFocus::Content;
    let mut model_rows = Vec::new();
    let mut effort_hits = Vec::new();
    let mut segmented_hits = Vec::new();
    let mut model_scroll: Option<(usize, usize, usize, usize, usize)> = None;
    let (lines, rel_cursor, input_x_offset) = if flow.current == OnboardingStep::Model {
        if let Some(picker) = &flow.model_picker {
            if picker.in_effort_stage() {
                let (lines, hits, effort_cursor) =
                    render_effort_panel(picker, content_width, content_focused, theme);
                effort_hits = hits
                    .into_iter()
                    .map(|(start, end, index)| (start, end, index, 1usize))
                    .collect();
                (lines, effort_cursor, 2u16)
            } else {
                let model_list_height = viewport;
                let mut list_budget = model_list_height.saturating_sub(4).max(1);
                if picker.selection.len() > list_budget {
                    list_budget = model_list_height.saturating_sub(5).max(1);
                }
                let list = render_model_list_panel(
                    picker,
                    content_width,
                    list_budget,
                    content_focused,
                    theme,
                );
                model_scroll = Some((
                    list.total_items,
                    list.list_height,
                    list.list_offset,
                    list.list_start_line,
                    model_list_height,
                ));
                model_rows = list
                    .row_hits
                    .iter()
                    .copied()
                    .filter(|(line_index, _)| *line_index < model_list_height)
                    .collect();
                let cursor = list
                    .cursor
                    .and_then(|(line, col)| (line < model_list_height).then_some((line, col)));
                (list.lines, cursor, 2u16)
            }
        } else {
            let current = if status.active_model.is_empty() || status.active_model == "no model" {
                rust_i18n::t!(super::strings::UNSET).to_string()
            } else {
                status.active_model.to_owned()
            };
            (
                vec![render_kv_row(
                    &KvRow {
                        label: rust_i18n::t!(super::strings::PRIMARY_MODEL).as_ref(),
                        value: &current,
                        meta: rust_i18n::t!(super::strings::LOADING_CATALOG).as_ref(),
                        inherited: false,
                        focused: content_focused,
                        muted_value: status.active_model.is_empty()
                            || status.active_model == "no model",
                        prefix: None,
                    },
                    18,
                    content_width,
                    theme,
                )],
                None,
                0u16,
            )
        }
    } else {
        let (lines, cursor, page_segmented_hits) =
            render_step_content(flow, status, content_width, theme);
        segmented_hits = page_segmented_hits;
        (lines, cursor, 0u16)
    };

    let total = lines.len();
    let model_page = flow.current == OnboardingStep::Model && flow.model_picker.is_some();
    let max_scroll = total.saturating_sub(viewport);
    let effective_scroll = if model_page {
        0
    } else {
        flow.scroll.min(max_scroll)
    };
    let visible: Vec<Line<'static>> = lines
        .iter()
        .skip(effective_scroll)
        .take(viewport)
        .cloned()
        .collect();
    frame.render_widget(Paragraph::new(visible), content_area);

    let mut scrollbar_metrics = None;
    if model_page {
        if let Some((total_items, list_height, list_offset, list_start_line, model_list_height)) =
            model_scroll
        {
            let visible_rows = list_height.min(model_list_height.saturating_sub(list_start_line));
            if total_items > visible_rows && visible_rows > 0 {
                let row_y = content_area.y.saturating_add(list_start_line as u16);
                hit_map.push_scroll_zone(
                    Rect::new(
                        content_area.x,
                        row_y,
                        content_area.width,
                        visible_rows as u16,
                    ),
                    ScrollZone::OverlayList,
                );
                let track_x = content_area
                    .x
                    .saturating_add(content_area.width.saturating_sub(2));
                let track = Rect::new(track_x, row_y, 1, visible_rows as u16);
                if let Some(scrollbar) = render_scrollbar(
                    frame,
                    track,
                    ScrollbarState {
                        total_items,
                        viewport_items: visible_rows,
                        offset: list_offset,
                    },
                    theme,
                    dragging_scrollbar == Some(ScrollbarZone::OverlayList),
                ) {
                    hit_map.push_scrollbar(ScrollbarZone::OverlayList, scrollbar, visible_rows);
                }
            }
        }
    } else if let Some(scrollbar_rect) = scrollbar_area
        && let Some(scrollbar) = render_scrollbar(
            frame,
            scrollbar_rect,
            ScrollbarState {
                total_items: total,
                viewport_items: viewport,
                offset: effective_scroll,
            },
            theme,
            dragging_scrollbar == Some(ScrollbarZone::OverlayPrimary),
        )
    {
        hit_map.push_scroll_zone(
            content_area.union(scrollbar.track_rect),
            ScrollZone::OverlayPrimary,
        );
        scrollbar_metrics = Some(scrollbar);
    }

    for (line_index, row_index) in row_lines_for_step(
        flow.current,
        status.available_providers.len(),
        status.acp_agents,
        status.extensions,
    ) {
        register_scrolled_row_hit(
            hit_map,
            content_area,
            line_index,
            effective_scroll,
            HitTarget::OnboardingRow(row_index),
        );
    }
    for (line_index, position) in model_rows {
        register_scrolled_row_hit(
            hit_map,
            content_area,
            line_index,
            effective_scroll,
            HitTarget::ModelRow(position),
        );
    }
    for (start, end, index, line_index) in effort_hits {
        if line_index >= effective_scroll {
            let row = content_area.y + (line_index - effective_scroll) as u16;
            if row < content_area.y + content_area.height {
                hit_map.push_target(
                    Rect::new(
                        content_area.x + 2 + start.min(u16::MAX as usize) as u16,
                        row,
                        end.saturating_sub(start).min(u16::MAX as usize) as u16,
                        1,
                    ),
                    HitTarget::ModelEffortOption(index),
                );
            }
        }
    }

    for (line_index, start, end, index) in segmented_hits {
        if line_index >= effective_scroll {
            let row = content_area.y + (line_index - effective_scroll) as u16;
            if row < content_area.y + content_area.height {
                hit_map.push_target(
                    Rect::new(
                        content_area.x + start.min(u16::MAX as usize) as u16,
                        row,
                        end.saturating_sub(start).min(u16::MAX as usize) as u16,
                        1,
                    ),
                    HitTarget::SegmentedOption { group: 1, index },
                );
            }
        }
    }

    let cursor = rel_cursor.and_then(|(line_index, prefix_cols)| {
        if line_index < effective_scroll {
            return None;
        }
        let row = content_area.y + (line_index - effective_scroll) as u16;
        (row < content_area.y + content_area.height).then_some((
            row,
            content_area.x + input_x_offset,
            prefix_cols,
            content_area.width.saturating_sub(input_x_offset + 2) as usize,
        ))
    });

    let metrics = ScreenRenderMetrics {
        body_area: content_area,
        scrollbar: scrollbar_metrics,
        title_row_y: base.title_row_y,
        bottom_row_y: base.bottom_row_y,
    };
    (cursor, metrics)
}

fn register_scrolled_row_hit(
    hit_map: &mut HitMap,
    content_area: Rect,
    line_index: usize,
    scroll: usize,
    target: HitTarget,
) {
    if line_index < scroll {
        return;
    }
    let visible = line_index - scroll;
    if visible >= content_area.height as usize {
        return;
    }
    hit_map.push_target(
        Rect::new(
            content_area.x,
            content_area.y + visible as u16,
            content_area.width,
            1,
        ),
        target,
    );
}

fn draw_setup_hub(
    frame: &mut Frame,
    area: Rect,
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> (Option<(u16, u16, usize, usize)>, ScreenRenderMetrics) {
    let width = area.width as usize;
    let hint_pairs: Vec<(&str, String)> = if flow.confirm_quit {
        vec![
            ("enter", tr(super::strings::QUIT_EXIT)),
            ("esc", tr(super::strings::QUIT_STAY)),
        ]
    } else {
        vec![
            ("↑↓", tr(super::strings::HINT_MOVE)),
            ("enter", tr(super::strings::HINT_OPEN)),
            ("ctrl+s", tr(super::strings::HINT_SCOPE)),
            ("esc", tr(super::strings::HINT_BACK)),
        ]
    };
    let hints = hint_pairs
        .iter()
        .map(|(key, label)| KeyHint { key, label })
        .collect::<Vec<_>>();
    let action_bar = render_action_bar_with_hits(&hints, false, width, theme);
    let scope_text = match flow.scope {
        lh_core::WriteScope::Project => " scope: project ",
        lh_core::WriteScope::Global => " scope: global ",
    };
    let breadcrumbs = ["lh", "setup"];
    let base = render_screen_with_metrics(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &breadcrumbs,
            right_chips: vec![Span::styled(
                scope_text,
                Style::default()
                    .fg(theme.pill_active_fg)
                    .bg(theme.pill_active_bg)
                    .add_modifier(Modifier::BOLD),
            )],
            body: Vec::new(),
            callout: None,
            bottom_line: action_bar.line.clone(),
            scroll: 0,
        },
        theme,
    );
    register_action_bar_keys(area, base.bottom_row_y, &action_bar, &hints, hit_map);
    let body = base.body_area;
    if body.height < 5 {
        return (None, base);
    }

    let has_provider = !status.connected_providers.is_empty();
    let has_model = !status.active_model.is_empty() && status.active_model != "no model";
    let mut y = body.y;
    if flow.confirm_quit {
        let text = format!(
            "{} {}",
            rust_i18n::t!(super::strings::QUIT_TITLE),
            rust_i18n::t!(super::strings::QUIT_BODY)
        );
        for line in
            render_status_banner(&text, StatusBannerTone::Warning, body.width as usize, theme)
        {
            frame.render_widget(Paragraph::new(line), Rect::new(body.x, y, body.width, 1));
            y = y.saturating_add(1);
        }
        let stay_text = format!("[ {} ]", tr(super::strings::QUIT_STAY));
        let exit_text = format!("[ {} ]", tr(super::strings::QUIT_EXIT));
        let stay_width = display_width(&stay_text).min(u16::MAX as usize) as u16;
        let exit_width = display_width(&exit_text).min(u16::MAX as usize) as u16;
        let buttons_y = y;
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::raw(glyphs::EMPTY_GUTTER),
                Span::styled(
                    stay_text.clone(),
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw("  "),
                Span::styled(
                    exit_text.clone(),
                    Style::default()
                        .fg(theme.warning)
                        .add_modifier(Modifier::BOLD),
                ),
            ])),
            Rect::new(body.x, buttons_y, body.width, 1),
        );
        let button_x = body
            .x
            .saturating_add(display_width(glyphs::EMPTY_GUTTER) as u16);
        hit_map.push_target(
            Rect::new(button_x, buttons_y, stay_width, 1),
            HitTarget::OnboardingQuitStay,
        );
        hit_map.push_target(
            Rect::new(
                button_x.saturating_add(stay_width).saturating_add(2),
                buttons_y,
                exit_width,
                1,
            ),
            HitTarget::OnboardingQuitExit,
        );
        y = y.saturating_add(1);
    } else if let Some((message, is_error)) = &flow.status_message {
        let tone = if *is_error {
            StatusBannerTone::Error
        } else {
            StatusBannerTone::Success
        };
        for line in render_status_banner(message, tone, body.width as usize, theme) {
            frame.render_widget(Paragraph::new(line), Rect::new(body.x, y, body.width, 1));
            y = y.saturating_add(1);
        }
    } else {
        let (text, tone) = if has_provider && has_model {
            (
                rust_i18n::t!(super::strings::HUB_READY).to_string(),
                StatusBannerTone::Success,
            )
        } else if !has_provider && !has_model {
            (
                rust_i18n::t!(super::strings::HUB_MISSING_BOTH).to_string(),
                StatusBannerTone::Warning,
            )
        } else if !has_provider {
            (
                rust_i18n::t!(super::strings::HUB_MISSING_PROVIDER).to_string(),
                StatusBannerTone::Warning,
            )
        } else {
            (
                rust_i18n::t!(super::strings::HUB_MISSING_MODEL).to_string(),
                StatusBannerTone::Warning,
            )
        };
        for line in render_status_banner(&text, tone, body.width as usize, theme) {
            frame.render_widget(Paragraph::new(line), Rect::new(body.x, y, body.width, 1));
            y = y.saturating_add(1);
        }
    }
    y = y.saturating_add(1);
    if y >= body.bottom() {
        return (None, base);
    }
    let panel_area = Rect::new(body.x, y, body.width, body.bottom().saturating_sub(y));
    let title = rust_i18n::t!(super::strings::HUB_TITLE).to_string();
    let (inner, _) = render_section_box(
        frame,
        panel_area,
        &PanelSpec {
            title: Some(&title),
            badge: None,
            focused: true,
            tone: PanelTone::Accent,
            fill_bg: Some(theme.surface_raised),
        },
        true,
        theme,
    );
    if inner.height == 0 {
        return (None, base);
    }

    let required = rust_i18n::t!(super::strings::REQUIRED).to_string();
    let optional = rust_i18n::t!(super::strings::OPTIONAL).to_string();
    let connected = rust_i18n::t!(super::strings::PROVIDER_CONNECTED).to_string();
    let not_connected = rust_i18n::t!(super::strings::PROVIDER_NOT_CONNECTED).to_string();
    let not_selected = rust_i18n::t!(super::strings::HUB_NOT_SELECTED).to_string();
    let provider_value = status
        .connected_providers
        .first()
        .map(|provider| format!("{provider} ({connected})"))
        .unwrap_or(not_connected);
    let model_value = if has_model {
        status.active_model.to_owned()
    } else {
        not_selected
    };
    let enabled_agents = status
        .acp_agents
        .iter()
        .filter(|agent| agent.enabled)
        .count();
    let general = if status.subagent_general_enabled {
        "on"
    } else {
        "off"
    };
    let details = [
        (
            OnboardingStep::Provider.label(),
            provider_value,
            required.clone(),
        ),
        (OnboardingStep::Model.label(), model_value, required.clone()),
        (
            OnboardingStep::Permissions.label(),
            status.permission_mode.to_owned(),
            optional.clone(),
        ),
        (
            OnboardingStep::Editing.label(),
            status.edit_mode.to_owned(),
            optional.clone(),
        ),
        (
            OnboardingStep::Subagents.label(),
            format!("general {general} · {enabled_agents} ACP agents"),
            optional.clone(),
        ),
        (
            OnboardingStep::Extensions.label(),
            rust_i18n::t!(super::strings::HUB_EXTENSIONS_DETAIL).to_string(),
            optional.clone(),
        ),
    ];
    for (index, (label, value, meta)) in details.iter().enumerate() {
        if index as u16 >= inner.height {
            break;
        }
        let row = render_kv_row(
            &KvRow {
                label: &format!("{}. {}", index + 1, label),
                value,
                meta,
                inherited: false,
                focused: flow.content_index == index,
                muted_value: index < 2 && value.contains("not "),
                prefix: None,
            },
            27,
            inner.width as usize,
            theme,
        );
        let row_y = inner.y + index as u16;
        frame.render_widget(
            Paragraph::new(row),
            Rect::new(inner.x, row_y, inner.width, 1),
        );
        hit_map.push_target(
            Rect::new(inner.x, row_y, inner.width, 1),
            HitTarget::OnboardingRow(index),
        );
    }

    let start_index = 6usize;
    let start_y = inner.y + 7u16.min(inner.height.saturating_sub(1));
    if start_y < inner.bottom() {
        let locked = !(has_provider && has_model);
        let label = format!("[ {} ]", rust_i18n::t!(super::strings::HUB_START));
        let value = if locked {
            rust_i18n::t!(super::strings::HUB_START_LOCKED).to_string()
        } else {
            String::new()
        };
        let row = render_kv_row(
            &KvRow {
                label: &label,
                value: &value,
                meta: "",
                inherited: false,
                focused: flow.content_index == start_index,
                muted_value: locked,
                prefix: None,
            },
            27,
            inner.width as usize,
            theme,
        );
        frame.render_widget(
            Paragraph::new(row),
            Rect::new(inner.x, start_y, inner.width, 1),
        );
        hit_map.push_target(
            Rect::new(inner.x, start_y, inner.width, 1),
            HitTarget::OnboardingRow(start_index),
        );
    }
    (None, base)
}

fn draw_step_progress(
    frame: &mut Frame,
    area: Rect,
    flow: &OnboardingFlow,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    let width = area.width as usize;
    let left = "lh › setup";
    let full: Vec<String> = OnboardingStep::ALL
        .iter()
        .map(|step| format!("{} {}", step.number(), step.label()))
        .collect();
    let compact: Vec<String> = OnboardingStep::ALL
        .iter()
        .map(|step| step.number().to_string())
        .collect();
    let separator = " · ";
    let separator_width = display_width(separator);
    let decorated_done = OnboardingStep::ALL
        .iter()
        .filter(|step| flow.status_of(**step) == StepStatus::Done)
        .count();
    let full_width: usize = full.iter().map(|item| display_width(item)).sum::<usize>()
        + separator_width * (full.len() - 1)
        + decorated_done * 2;
    let compact_width: usize = compact
        .iter()
        .map(|item| display_width(item))
        .sum::<usize>()
        + separator_width * (compact.len() - 1);
    let available = width.saturating_sub(display_width(left) + 4);
    let use_full_labels = full_width <= available;
    let items = if use_full_labels {
        full
    } else if compact_width <= available {
        compact
    } else {
        vec![
            rust_i18n::t!(
                "onboarding.step_compact",
                number = flow.current.number(),
                total = OnboardingStep::ALL.len()
            )
            .to_string(),
        ]
    };
    let step_indexes: Vec<usize> = if items.len() == OnboardingStep::ALL.len() {
        OnboardingStep::ALL
            .iter()
            .map(|step| step.index())
            .collect()
    } else {
        vec![flow.current.index()]
    };
    let items_width: usize = items.iter().map(|item| display_width(item)).sum::<usize>()
        + separator_width * items.len().saturating_sub(1)
        + if use_full_labels {
            decorated_done * 2
        } else {
            0
        };
    if items_width + display_width(left) + 2 > width {
        return;
    }
    let right_start = width.saturating_sub(1 + items_width);
    let gap = right_start.saturating_sub(display_width(left));
    let mut spans = vec![
        Span::styled(
            left,
            Style::default()
                .fg(theme.title)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" ".repeat(gap)),
    ];
    let mut column = right_start;
    for (position, item) in items.iter().enumerate() {
        if position > 0 {
            spans.push(Span::styled(
                separator,
                Style::default().fg(theme.text_faint),
            ));
            column += separator_width;
        }
        let index = step_indexes[position];
        let step = OnboardingStep::ALL[index];
        let status = flow.status_of(step);
        let text = if status == StepStatus::Done && use_full_labels {
            format!("{} {}", glyphs::ON, item)
        } else {
            item.clone()
        };
        let item_width = display_width(&text);
        let style = if status == StepStatus::Current {
            Style::default()
                .fg(theme.pill_active_fg)
                .bg(theme.pill_active_bg)
                .add_modifier(Modifier::BOLD)
        } else if status == StepStatus::Done {
            Style::default().fg(theme.success)
        } else {
            Style::default().fg(theme.text_muted)
        };
        spans.push(Span::styled(text, style));
        hit_map.push_target(
            Rect::new(
                area.x + column.min(u16::MAX as usize) as u16,
                area.y,
                item_width.min(u16::MAX as usize) as u16,
                1,
            ),
            HitTarget::OnboardingStep(index),
        );
        column += item_width;
    }
    frame.render_widget(
        Paragraph::new(Line::from(spans)),
        Rect::new(area.x, area.y, area.width, 1),
    );
}

fn draw_page_header(
    frame: &mut Frame,
    area: Rect,
    flow: &OnboardingFlow,
    description_lines: &[String],
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    if area.height == 0 {
        return;
    }
    let width = area.width as usize;
    let title = flow.current.title();
    let requirement = if flow.current.is_required() {
        rust_i18n::t!(super::strings::REQUIRED).to_string()
    } else {
        rust_i18n::t!(super::strings::OPTIONAL).to_string()
    };
    let requirement_color = if flow.current.is_required() {
        theme.warning
    } else {
        theme.text_muted
    };
    let scope_index = match flow.scope {
        lh_core::WriteScope::Project => 0,
        lh_core::WriteScope::Global => 1,
    };
    let chips = render_chip_group_with_hits(
        "scope",
        &["[project]", "[global]"],
        scope_index,
        Some("ctrl+s"),
        theme,
    );
    let chips_width: usize = chips
        .spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();
    let right_start = width.saturating_sub(1 + chips_width);
    let left_width = display_width(glyphs::EMPTY_GUTTER)
        + display_width(&title)
        + 2
        + display_width(&requirement)
        + 2;
    let (chip_x, chip_y) = if right_start > left_width {
        (right_start, area.y)
    } else {
        (0, area.y + 1)
    };
    let spans = vec![
        Span::raw(glyphs::EMPTY_GUTTER),
        Span::styled(
            title,
            Style::default()
                .fg(theme.title)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            format!("[{requirement}]"),
            Style::default().fg(requirement_color),
        ),
    ];
    frame.render_widget(
        Paragraph::new(Line::from(spans)),
        Rect::new(area.x, area.y, area.width, 1),
    );
    if chip_y < area.y + area.height && chip_x < width {
        frame.render_widget(
            Paragraph::new(Line::from(chips.spans)),
            Rect::new(
                area.x + chip_x.min(u16::MAX as usize) as u16,
                chip_y,
                (width - chip_x).min(u16::MAX as usize) as u16,
                1,
            ),
        );
    }
    for (start, end, index) in chips.ranges {
        if chip_x + end <= width {
            hit_map.push_target(
                Rect::new(
                    area.x + (chip_x + start).min(u16::MAX as usize) as u16,
                    chip_y,
                    end.saturating_sub(start).min(u16::MAX as usize) as u16,
                    1,
                ),
                HitTarget::ChipOption { group: 0, index },
            );
        }
    }
    let description_row_offset = if chip_y == area.y { 1 } else { 2 };
    for (index, line) in description_lines.iter().enumerate() {
        let row = area.y + description_row_offset + index as u16;
        if row >= area.y + area.height {
            break;
        }
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!("{}{line}", glyphs::EMPTY_GUTTER),
                Style::default().fg(theme.text_muted),
            ))),
            Rect::new(area.x, row, area.width, 1),
        );
    }
}
