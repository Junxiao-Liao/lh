use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::steps::{OnboardingFlow, OnboardingStep, SetupFocus, StepStatus};
use crate::{
    config::{AcpAgentSummary, ExtensionSummary},
    models::{render_effort_panel, render_model_list_panel},
    theme::Theme,
    transcript::display_width,
    ui::{
        HitMap, HitTarget, KeyHint, KvRow, PanelSpec, PanelTone, ScreenFrame, ScreenRenderMetrics,
        ScrollZone, ScrollbarState, ScrollbarZone, StatusBannerTone, box_lines, glyphs,
        register_action_bar_keys, render_action_bar_with_hits, render_chip_group_with_hits, render_kv_row,
        render_screen_with_metrics, render_scrollbar,
        render_section_box, render_section_header, render_segmented_with_hits, render_status_banner,
    },
};

type SegmentedHitLines = Vec<(usize, usize, usize, usize)>;
type StepContentRender = (Vec<Line<'static>>, Option<(usize, usize)>, SegmentedHitLines);
type SubagentStepRender = (Vec<Line<'static>>, SegmentedHitLines);

fn tr(key: &str) -> String {
    rust_i18n::t!(key).to_string()
}

fn subpage_hint_pairs(flow: &OnboardingFlow, status: &OnboardingStatus<'_>) -> Vec<(&'static str, String)> {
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
        OnboardingStep::Extensions => vec![
            ("esc", back),
        ],
    }
}

pub struct OnboardingStatus<'a> {
    pub connected_providers: Vec<&'a str>,
    pub available_providers: Vec<&'a str>,
    pub active_model: &'a str,
    pub thinking: f64,
    pub permission_mode: &'a str,
    pub reviewer_model: Option<&'a str>,
    pub edit_mode: &'a str,
    pub edit_apply_model: Option<&'a str>,
    pub subagent_general_enabled: bool,
    pub subagent_runner: &'a str,
    pub acp_agents: &'a [AcpAgentSummary],
    pub extensions: &'a [ExtensionSummary],
}

pub fn permission_modes() -> &'static [(&'static str, &'static str, &'static str)] {
    #[cfg(feature = "bundled")]
    {
        &[
            (
                "manual",
                "onboarding.permission_manual_summary",
                "onboarding.permission_manual_description",
            ),
            (
                "allow_edits",
                "onboarding.permission_allow_edits_summary",
                "onboarding.permission_allow_edits_description",
            ),
            (
                "auto",
                "onboarding.permission_auto_summary",
                "onboarding.permission_auto_description",
            ),
            (
                "more_auto",
                "onboarding.permission_more_auto_summary",
                "onboarding.permission_more_auto_description",
            ),
            (
                "yolo",
                "onboarding.permission_yolo_summary",
                "onboarding.permission_yolo_description",
            ),
        ]
    }
    #[cfg(not(feature = "bundled"))]
    {
        &[
            (
                "manual",
                "onboarding.permission_manual_summary",
                "onboarding.permission_manual_description",
            ),
            (
                "allow_edits",
                "onboarding.permission_allow_edits_summary",
                "onboarding.permission_allow_edits_description",
            ),
            (
                "auto",
                "onboarding.permission_auto_summary",
                "onboarding.permission_auto_description",
            ),
            (
                "yolo",
                "onboarding.permission_yolo_summary",
                "onboarding.permission_yolo_description",
            ),
        ]
    }
}

pub fn edit_modes() -> &'static [(&'static str, &'static str, &'static str)] {
    &[
        (
            "exact",
            "onboarding.edit_exact_summary",
            "onboarding.edit_exact_description",
        ),
        (
            "hashline",
            "onboarding.edit_hashline_summary",
            "onboarding.edit_hashline_description",
        ),
        (
            "search_replace",
            "onboarding.edit_search_replace_summary",
            "onboarding.edit_search_replace_description",
        ),
        (
            "patch",
            "onboarding.edit_patch_summary",
            "onboarding.edit_patch_description",
        ),
        (
            "lazy",
            "onboarding.edit_lazy_summary",
            "onboarding.edit_lazy_description",
        ),
    ]
}

pub(crate) fn onboarding_description_lines(step: OnboardingStep, width: usize) -> Vec<String> {
    crate::transcript::wrap_line(&step.description(), width.saturating_sub(2).max(8))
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
        let color = if *is_error { theme.error } else { theme.success };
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
                let cursor = effort_cursor;
                (lines, cursor, 2u16)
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
                        muted_value: status.active_model.is_empty() || status.active_model == "no model",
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
        let (lines, cursor, page_segmented_hits) = render_step_content(
            flow,
            status,
            content_width,
            usize::MAX / 2,
            theme,
        );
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
        if let Some((total_items, list_height, list_offset, list_start_line, model_list_height)) = model_scroll {
            let visible_rows = list_height.min(model_list_height.saturating_sub(list_start_line));
            if total_items > visible_rows && visible_rows > 0 {
                let row_y = content_area.y.saturating_add(list_start_line as u16);
                hit_map.push_scroll_zone(
                    Rect::new(content_area.x, row_y, content_area.width, visible_rows as u16),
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
        hit_map.push_scroll_zone(content_area.union(scrollbar.track_rect), ScrollZone::OverlayPrimary);
        scrollbar_metrics = Some(scrollbar);
    }

    for (line_index, row_index) in static_row_lines(flow, status) {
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
            content_area
                .width
                .saturating_sub(input_x_offset + 2) as usize,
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
        for line in render_status_banner(&text, StatusBannerTone::Warning, body.width as usize, theme) {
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
        let button_x = body.x.saturating_add(display_width(glyphs::EMPTY_GUTTER) as u16);
        hit_map.push_target(Rect::new(button_x, buttons_y, stay_width, 1), HitTarget::OnboardingQuitStay);
        hit_map.push_target(
            Rect::new(button_x.saturating_add(stay_width).saturating_add(2), buttons_y, exit_width, 1),
            HitTarget::OnboardingQuitExit,
        );
        y = y.saturating_add(1);
    } else if let Some((message, is_error)) = &flow.status_message {
        let tone = if *is_error { StatusBannerTone::Error } else { StatusBannerTone::Success };
        for line in render_status_banner(message, tone, body.width as usize, theme) {
            frame.render_widget(Paragraph::new(line), Rect::new(body.x, y, body.width, 1));
            y = y.saturating_add(1);
        }
    } else {
        let (text, tone) = if has_provider && has_model {
            (rust_i18n::t!(super::strings::HUB_READY).to_string(), StatusBannerTone::Success)
        } else if !has_provider && !has_model {
            (rust_i18n::t!(super::strings::HUB_MISSING_BOTH).to_string(), StatusBannerTone::Warning)
        } else if !has_provider {
            (rust_i18n::t!(super::strings::HUB_MISSING_PROVIDER).to_string(), StatusBannerTone::Warning)
        } else {
            (rust_i18n::t!(super::strings::HUB_MISSING_MODEL).to_string(), StatusBannerTone::Warning)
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
    let enabled_agents = status.acp_agents.iter().filter(|agent| agent.enabled).count();
    let general = if status.subagent_general_enabled { "on" } else { "off" };
    let details = [
        (OnboardingStep::Provider.label(), provider_value, required.clone()),
        (OnboardingStep::Model.label(), model_value, required.clone()),
        (OnboardingStep::Permissions.label(), status.permission_mode.to_owned(), optional.clone()),
        (OnboardingStep::Editing.label(), status.edit_mode.to_owned(), optional.clone()),
        (OnboardingStep::Subagents.label(), format!("general {general} · {enabled_agents} ACP agents"), optional.clone()),
        (OnboardingStep::Extensions.label(), rust_i18n::t!(super::strings::HUB_EXTENSIONS_DETAIL).to_string(), optional.clone()),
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
        frame.render_widget(Paragraph::new(row), Rect::new(inner.x, row_y, inner.width, 1));
        hit_map.push_target(Rect::new(inner.x, row_y, inner.width, 1), HitTarget::OnboardingRow(index));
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
        frame.render_widget(Paragraph::new(row), Rect::new(inner.x, start_y, inner.width, 1));
        hit_map.push_target(Rect::new(inner.x, start_y, inner.width, 1), HitTarget::OnboardingRow(start_index));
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
    let compact_width: usize = compact.iter().map(|item| display_width(item)).sum::<usize>()
        + separator_width * (compact.len() - 1);
    let available = width.saturating_sub(display_width(left) + 4);
    let use_full_labels = full_width <= available;
    let items = if use_full_labels {
        full
    } else if compact_width <= available {
        compact
    } else {
        vec![rust_i18n::t!(
            "onboarding.step_compact",
            number = flow.current.number(),
            total = OnboardingStep::ALL.len()
        )
        .to_string()]
    };
    let step_indexes: Vec<usize> = if items.len() == OnboardingStep::ALL.len() {
        OnboardingStep::ALL.iter().map(|step| step.index()).collect()
    } else {
        vec![flow.current.index()]
    };
    let items_width: usize = items.iter().map(|item| display_width(item)).sum::<usize>()
        + separator_width * items.len().saturating_sub(1)
        + if use_full_labels { decorated_done * 2 } else { 0 };
    if items_width + display_width(left) + 2 > width {
        return;
    }
    let right_start = width.saturating_sub(1 + items_width);
    let gap = right_start.saturating_sub(display_width(left));
    let mut spans = vec![
        Span::styled(left, Style::default().fg(theme.title).add_modifier(Modifier::BOLD)),
        Span::raw(" ".repeat(gap)),
    ];
    let mut column = right_start;
    for (position, item) in items.iter().enumerate() {
        if position > 0 {
            spans.push(Span::styled(separator, Style::default().fg(theme.text_faint)));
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
            Style::default().fg(theme.title).add_modifier(Modifier::BOLD),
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

fn static_row_lines(flow: &OnboardingFlow, status: &OnboardingStatus<'_>) -> Vec<(usize, usize)> {
    row_lines_for_step(
        flow.current,
        status.available_providers.len(),
        status.acp_agents,
        status.extensions,
    )
}

pub(crate) fn row_lines_for_step(
    step: OnboardingStep,
    provider_count: usize,
    acp_agents: &[AcpAgentSummary],
    extensions: &[ExtensionSummary],
) -> Vec<(usize, usize)> {
    match step {
        OnboardingStep::Provider => (0..=provider_count)
            .map(|index| (index, index))
            .collect(),
        OnboardingStep::Permissions => (0..permission_modes().len())
            .map(|index| (index, index))
            .collect(),
        OnboardingStep::Editing => (0..edit_modes().len())
            .map(|index| (index, index))
            .collect(),
        OnboardingStep::Subagents => {
            let has_backend = acp_agents.iter().any(|agent| agent.enabled);
            let mut rows = vec![(0usize, 0usize)];
            if has_backend {
                rows.push((1, 1));
            }
            let first_agent_line = if has_backend { 4 } else { 3 };
            let first_agent_row = if has_backend { 2 } else { 1 };
            for index in 0..acp_agents.len() {
                rows.push((first_agent_line + index, first_agent_row + index));
            }
            let add_line = first_agent_line + acp_agents.len().max(1);
            rows.push((add_line, first_agent_row + acp_agents.len()));
            rows
        }
        OnboardingStep::Extensions => {
            let mut rows = Vec::new();
            let mut line_index = 0usize;
            let mut row_index = 0usize;
            for (section_index, (_, group)) in ordered_extension_groups(extensions).iter().enumerate() {
                if section_index > 0 {
                    line_index += 1;
                }
                line_index += 1;
                for _ in group {
                    rows.push((line_index, row_index));
                    line_index += 1;
                    row_index += 1;
                }
            }
            rows
        }
        OnboardingStep::Model => Vec::new(),
    }
}

fn render_step_content(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    width: usize,
    budget: usize,
    theme: &Theme,
) -> StepContentRender {
    let mut lines = Vec::new();
    let content_focused = flow.focus == SetupFocus::Content;
    let remaining_budget = budget.max(3);
    let cursor = None;
    let mut segmented_hits = Vec::new();

    match flow.current {
        OnboardingStep::Provider => {
            lines.extend(render_provider_step(
                flow,
                status,
                content_focused,
                width,
                theme,
            ));
        }
        OnboardingStep::Model => {}
        OnboardingStep::Permissions => {
            lines.extend(render_permissions_step(
                flow,
                status,
                content_focused,
                width,
                theme,
            ));
        }
        OnboardingStep::Editing => {
            lines.extend(render_editing_step(
                flow,
                status,
                content_focused,
                width,
                theme,
            ));
        }
        OnboardingStep::Subagents => {
            let (subagent_lines, subagent_hits) = render_subagents_step(
                flow,
                status,
                content_focused,
                width,
                theme,
            );
            let offset = lines.len();
            segmented_hits.extend(
                subagent_hits
                    .into_iter()
                    .map(|(line, start, end, index)| (offset + line, start, end, index)),
            );
            lines.extend(subagent_lines);
        }
        OnboardingStep::Extensions => {
            lines.extend(render_extensions_step(
                flow,
                status,
                content_focused,
                width,
                remaining_budget,
                theme,
            ));
        }
    }

    (lines, cursor, segmented_hits)
}

fn render_provider_step(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    content_focused: bool,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let label_width = status
        .available_providers
        .iter()
        .map(|p| display_width(p) + 4)
        .max()
        .unwrap_or(14)
        .clamp(14, 22);

    for (idx, provider) in status.available_providers.iter().enumerate() {
        let is_connected = status.connected_providers.contains(provider);
        let is_focused = content_focused && flow.content_index == idx;
        let glyph = if is_connected {
            glyphs::ON
        } else {
            glyphs::OFF
        };
        let label = format!("{glyph} {provider}");
        let connected_text = rust_i18n::t!(super::strings::PROVIDER_CONNECTED).to_string();
        let not_connected_text = rust_i18n::t!(super::strings::PROVIDER_NOT_CONNECTED).to_string();
        let value = if is_connected {
            connected_text.as_str()
        } else {
            not_connected_text.as_str()
        };
        let mut line = render_kv_row(
            &KvRow {
                label: &label,
                value,
                meta: "",
                inherited: false,
                focused: is_focused,
                muted_value: !is_connected,
                prefix: None,
            },
            label_width,
            width,
            theme,
        );
        if is_connected && line.spans.len() >= 2 {
            line.spans[1].style = Style::default().fg(theme.success);
        }
        lines.push(line);
    }

    let add_idx = status.available_providers.len();
    let add_focused = content_focused && flow.content_index == add_idx;
    lines.push(render_kv_row(
        &KvRow {
            label: rust_i18n::t!(super::strings::ADD_CUSTOM_PROVIDER).as_ref(),
            value: "",
            meta: "",
            inherited: false,
            focused: add_focused,
            muted_value: false,
            prefix: None,
        },
        label_width,
        width,
        theme,
    ));
    lines
}

fn render_permissions_step(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    content_focused: bool,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let modes = permission_modes();
    let label_width = modes
        .iter()
        .map(|(name, _, _)| display_width(name) + 4)
        .max()
        .unwrap_or(14)
        .clamp(14, 22);

    modes
        .iter()
        .enumerate()
        .map(|(idx, (mode, _, desc))| {
            let is_active = status.permission_mode == *mode;
            let is_focused = content_focused && flow.content_index == idx;
            let glyph = if is_active { glyphs::ON } else { glyphs::OFF };
            let label = format!("{glyph} {mode}");
            let description = rust_i18n::t!(*desc).to_string();
            let active_text = rust_i18n::t!("onboarding.active").to_string();
            render_kv_row(
                &KvRow {
                    label: &label,
                    value: &description,
                    meta: if is_active { active_text.as_str() } else { "" },
                    inherited: false,
                    focused: is_focused,
                    muted_value: !is_focused && !is_active,
                    prefix: None,
                },
                label_width,
                width,
                theme,
            )
        })
        .collect()
}

fn render_editing_step(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    content_focused: bool,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let modes = edit_modes();
    let label_width = modes
        .iter()
        .map(|(name, _, _)| display_width(name) + 4)
        .max()
        .unwrap_or(16)
        .clamp(16, 22);

    modes
        .iter()
        .enumerate()
        .map(|(idx, (mode, _, desc))| {
            let is_active = status.edit_mode == *mode;
            let is_focused = content_focused && flow.content_index == idx;
            let glyph = if is_active { glyphs::ON } else { glyphs::OFF };
            let label = format!("{glyph} {mode}");
            let description = rust_i18n::t!(*desc).to_string();
            let active_text = rust_i18n::t!("onboarding.active").to_string();
            render_kv_row(
                &KvRow {
                    label: &label,
                    value: &description,
                    meta: if is_active { active_text.as_str() } else { "" },
                    inherited: false,
                    focused: is_focused,
                    muted_value: !is_focused && !is_active,
                    prefix: None,
                },
                label_width,
                width,
                theme,
            )
        })
        .collect()
}

fn render_subagents_step(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    content_focused: bool,
    width: usize,
    theme: &Theme,
) -> SubagentStepRender {
    let mut lines = Vec::new();
    let mut backend_hits = Vec::new();
    let general_val = if status.subagent_general_enabled {
        format!("{}  {}", glyphs::ON, rust_i18n::t!("onboarding.on"))
    } else {
        format!("{}  {}", glyphs::OFF, rust_i18n::t!("onboarding.off"))
    };
    lines.push(render_kv_row(
        &KvRow {
            label: rust_i18n::t!(super::strings::GENERAL_SUBAGENT).as_ref(),
            value: &general_val,
            meta: "",
            inherited: false,
            focused: content_focused && flow.content_index == 0,
            muted_value: !status.subagent_general_enabled,
            prefix: None,
        },
        20,
        width,
        theme,
    ));

    let has_enabled_acp = status.acp_agents.iter().any(|agent| agent.enabled);
    if has_enabled_acp {
    let built_in_label = rust_i18n::t!("onboarding.built_in").to_string();
    let mut backend_options: Vec<&str> = vec![built_in_label.as_str()];
        for agent in status.acp_agents {
            if agent.enabled {
                backend_options.push(agent.name.as_str());
            }
        }
        let selected_backend = if status.subagent_runner.is_empty() || status.subagent_runner == "lh" {
            0
        } else {
            status
                .acp_agents
                .iter()
                .filter(|agent| agent.enabled)
                .position(|agent| agent.name == status.subagent_runner)
                .map(|position| position + 1)
                .unwrap_or(0)
        };
        let backend_focused = content_focused && flow.content_index == 1;
        let mut backend_spans = vec![
            if backend_focused {
                Span::styled(
                    glyphs::FOCUS_GUTTER,
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                )
            } else {
                Span::raw(glyphs::EMPTY_GUTTER)
            },
            Span::styled(
                format!("{:<20}", rust_i18n::t!(super::strings::BACKEND)),
                if backend_focused {
                    Style::default()
                        .fg(theme.text_strong)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(theme.text)
                },
            ),
        ];
        let segmented = render_segmented_with_hits(
            &backend_options,
            selected_backend,
            backend_focused,
            theme,
        );
        backend_hits = segmented
            .ranges
            .iter()
            .map(|(start, end, index)| (1usize, start + 22, end + 22, *index))
            .collect();
        backend_spans.extend(segmented.spans);
        lines.push(Line::from(backend_spans));
    }

    lines.push(Line::default());
    lines.push(render_section_header(rust_i18n::t!(super::strings::AGENTS_ACP_HEADING).as_ref(), theme));
    if status.acp_agents.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("{}{}", glyphs::EMPTY_GUTTER, rust_i18n::t!(super::strings::NONE_INSTALLED)),
            Style::default().fg(theme.text_faint),
        )));
    } else {
        for (idx, agent) in status.acp_agents.iter().enumerate() {
            let row_idx = if has_enabled_acp { 2 + idx } else { 1 + idx };
            let is_focused = content_focused && flow.content_index == row_idx;
            let glyph = if agent.enabled {
                glyphs::ON
            } else {
                glyphs::OFF
            };
            let label = format!("{glyph} {}", agent.name);
            let meta = match &agent.found_path {
                Some(path) => rust_i18n::t!("onboarding.found_path", path = path.as_str()).to_string(),
                None if agent.enabled => rust_i18n::t!("onboarding.not_found_bang").to_string(),
                None => rust_i18n::t!("onboarding.not_found").to_string(),
            };
            let mut line = render_kv_row(
                &KvRow {
                    label: &label,
                    value: &agent.description,
                    meta: &meta,
                    inherited: false,
                    focused: is_focused,
                    muted_value: false,
                    prefix: None,
                },
                14,
                width,
                theme,
            );
            if agent.enabled
                && agent.found_path.is_none()
                && let Some(last) = line.spans.last_mut()
            {
                last.style = Style::default().fg(theme.warning);
            }
            lines.push(line);
        }
    }
    let add_row = if has_enabled_acp {
        2 + status.acp_agents.len()
    } else {
        1 + status.acp_agents.len()
    };
    let add_focused = content_focused && flow.content_index == add_row;
    lines.push(render_kv_row(
        &KvRow {
            label: rust_i18n::t!(super::strings::ADD_EXTERNAL_AGENT).as_ref(),
            value: rust_i18n::t!(super::strings::ADD_EXTERNAL_AGENT_DETAIL).as_ref(),
            meta: "",
            inherited: false,
            focused: add_focused,
            muted_value: false,
            prefix: None,
        },
        28,
        width,
        theme,
    ));
    (lines, backend_hits)
}

pub fn ordered_extension_groups(
    extensions: &[ExtensionSummary],
) -> Vec<(&'static str, Vec<&ExtensionSummary>)> {
    let providers: Vec<&ExtensionSummary> = extensions
        .iter()
        .filter(|ext| ext.provider_id.is_some() && ext.acp_agent.is_none())
        .collect();
    let tools: Vec<&ExtensionSummary> = extensions
        .iter()
        .filter(|ext| ext.provider_id.is_none() && ext.acp_agent.is_none() && !ext.tools.is_empty())
        .collect();
    let acp: Vec<&ExtensionSummary> = extensions
        .iter()
        .filter(|ext| ext.acp_agent.is_some())
        .collect();
    let other: Vec<&ExtensionSummary> = extensions
        .iter()
        .filter(|ext| ext.provider_id.is_none() && ext.acp_agent.is_none() && ext.tools.is_empty())
        .collect();
    let mut ordered = Vec::new();
    if !providers.is_empty() {
        ordered.push((super::strings::EXTENSIONS_PROVIDERS, providers));
    }
    if !tools.is_empty() {
        ordered.push((super::strings::EXTENSIONS_TOOLS, tools));
    }
    if !acp.is_empty() {
        ordered.push((super::strings::EXTENSIONS_AGENTS, acp));
    }
    if !other.is_empty() {
        ordered.push((super::strings::EXTENSIONS_OTHER, other));
    }
    ordered
}

pub fn flat_ordered_extensions(
    extensions: &[ExtensionSummary],
) -> Vec<&ExtensionSummary> {
    ordered_extension_groups(extensions)
        .into_iter()
        .flat_map(|(_, group)| group)
        .collect()
}

fn render_extensions_step(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    content_focused: bool,
    width: usize,
    budget: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    if status.extensions.is_empty() {
        return vec![Line::from(Span::styled(
            format!("{}{}", glyphs::EMPTY_GUTTER, rust_i18n::t!(super::strings::EMPTY_EXTENSIONS)),
            Style::default().fg(theme.text_faint),
        ))];
    }

    let ordered = ordered_extension_groups(status.extensions);

    let label_width = status
        .extensions
        .iter()
        .map(|ext| display_width(&ext.name) + 4)
        .max()
        .unwrap_or(16)
        .clamp(16, 22);

    let mut lines = Vec::new();
    let mut row_idx = 0usize;
    let mut focused_line = 0usize;

    for (sec_idx, (header, group)) in ordered.into_iter().enumerate() {
        if sec_idx > 0 {
            lines.push(Line::default());
        }
        lines.push(render_section_header(rust_i18n::t!(header).as_ref(), theme));
        for ext in group {
            let is_focused = content_focused && flow.content_index == row_idx;
            if is_focused {
                focused_line = lines.len();
            }
            row_idx += 1;

            let (glyph, desc, meta, warn) = if let Some(acp) = &ext.acp_agent {
                let g = if acp.enabled { glyphs::ON } else { glyphs::OFF };
                let m = match &acp.found_path {
                    Some(path) => rust_i18n::t!("onboarding.found_path", path = path.as_str()).to_string(),
                    None if acp.enabled => rust_i18n::t!("onboarding.not_found_bang").to_string(),
                    None => rust_i18n::t!("onboarding.not_found").to_string(),
                };
                (
                    g,
                    acp.description.clone(),
                    m,
                    acp.enabled && acp.found_path.is_none(),
                )
            } else {
                (
                    "",
                    ext.description.clone().unwrap_or_else(|| {
                        rust_i18n::t!(super::strings::EXTENSION_FALLBACK).to_string()
                    }),
                    ext.source_label.clone(),
                    false,
                )
            };
            let label = if glyph.is_empty() {
                ext.name.clone()
            } else {
                format!("{glyph} {}", ext.name)
            };
            let mut line = render_kv_row(
                &KvRow {
                    label: &label,
                    value: &desc,
                    meta: &meta,
                    inherited: false,
                    focused: is_focused,
                    muted_value: false,
                    prefix: None,
                },
                label_width,
                width,
                theme,
            );
            if warn
                && let Some(last) = line.spans.last_mut()
            {
                last.style = Style::default().fg(theme.warning);
            }
            lines.push(line);
        }
    }

    let _ = budget;
    let _ = focused_line;
    lines
}
