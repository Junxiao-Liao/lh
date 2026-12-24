mod chrome;
mod hub;
mod step_body;

use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};

use self::{
    chrome::{draw_page_header, draw_step_progress},
    hub::draw_setup_hub,
    step_body::{
        StepHitsSpec, StepScrollbarSpec, build_step_body, draw_step_scrollbar, register_step_hits,
    },
};
use crate::{
    onboarding::{
        catalog::{OnboardingStatus, onboarding_description_lines},
        steps::{OnboardingFlow, OnboardingStep, SetupFocus},
        strings,
    },
    theme::Theme,
    ui::{
        HitMap, KeyHint, PanelSpec, PanelTone, ScreenFrame, ScreenRenderMetrics, ScrollbarZone,
        box_lines, glyphs, register_action_bar_keys, register_box_line_regions,
        render_action_bar_with_hits, render_screen_with_metrics_hits, render_section_box, tr,
    },
};

fn subpage_hint_pairs(flow: &OnboardingFlow) -> Vec<(&'static str, String)> {
    let back = tr(strings::HINT_BACK);
    let scope = tr(strings::HINT_SCOPE);
    match flow.current {
        OnboardingStep::Provider => vec![
            ("tab", tr(strings::HINT_STEPS)),
            ("↑↓", tr(strings::HINT_MOVE)),
            ("enter", tr(strings::HINT_OPEN)),
            ("ctrl+s", scope),
            ("esc", back),
        ],
        OnboardingStep::Model => {
            let mut enter_label = tr(strings::HINT_OPEN);
            let mut esc_label = back;
            if let Some(picker) = &flow.model_picker {
                if picker.in_effort_stage() {
                    enter_label = tr(strings::HINT_SAVE);
                    esc_label = tr(strings::HINT_BACK);
                } else if picker.is_inherit_selected() {
                    enter_label = tr(strings::HINT_INHERIT);
                } else if picker.highlighted_supports_reasoning() {
                    enter_label = tr(strings::HINT_NEXT_EFFORT);
                } else {
                    enter_label = tr(strings::HINT_SELECT_MODEL);
                }
            }
            vec![
                ("tab", tr(strings::HINT_STEPS)),
                ("↑↓", tr(strings::HINT_MOVE)),
                ("enter", enter_label),
                ("ctrl+s", scope),
                ("esc", esc_label),
            ]
        }
        OnboardingStep::Permissions | OnboardingStep::Editing => vec![
            ("tab", tr(strings::HINT_STEPS)),
            ("↑↓", tr(strings::HINT_MOVE)),
            ("enter", tr(strings::HINT_SAVE)),
            ("ctrl+s", scope),
            ("esc", back),
        ],
        OnboardingStep::Subagents => vec![("tab", tr(strings::HINT_STEPS)), ("esc", back)],
        OnboardingStep::Extensions => vec![
            ("tab", tr(strings::HINT_STEPS)),
            ("↑↓", tr(strings::HINT_MOVE)),
            ("esc", back),
        ],
    }
}

pub struct OnboardingDrawSpec<'a> {
    pub flow: &'a OnboardingFlow,
    pub status: &'a OnboardingStatus<'a>,
    pub dragging_scrollbar: Option<ScrollbarZone>,
}

fn draw_quit_and_status(
    frame: &mut Frame<'_>,
    middle: Rect,
    mut cursor_y: u16,
    flow: &OnboardingFlow,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> u16 {
    if flow.confirm_quit {
        let title = rust_i18n::t!(strings::QUIT_TITLE).to_string();
        let body = rust_i18n::t!(strings::QUIT_BODY).to_string();
        let lines = box_lines(
            Some(&title),
            None,
            vec![Line::from(Span::styled(
                body,
                Style::default().fg(theme.text),
            ))],
            middle.width as usize,
            false,
            PanelTone::Warning,
            theme,
        );
        let height = lines.len().min(middle.height as usize) as u16;
        let box_area = Rect::new(middle.x, cursor_y, middle.width, height);
        register_box_line_regions(hit_map, &lines, box_area, 0);
        frame.render_widget(Paragraph::new(lines), box_area);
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
    cursor_y
}

pub fn draw_onboarding_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &OnboardingDrawSpec<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> (Option<(u16, u16, usize, usize)>, ScreenRenderMetrics) {
    let OnboardingDrawSpec {
        flow,
        status,
        dragging_scrollbar,
    } = *spec;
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
    let hint_pairs = subpage_hint_pairs(flow);
    let hints = hint_pairs
        .iter()
        .map(|(key, label)| KeyHint { key, label })
        .collect::<Vec<_>>();
    let action_bar = render_action_bar_with_hits(&hints, width, theme);
    let breadcrumb_setup = rust_i18n::t!("onboarding.breadcrumb_setup").to_string();
    let breadcrumbs: Vec<&str> = vec!["lh", breadcrumb_setup.as_str()];
    let base = render_screen_with_metrics_hits(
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
        hit_map,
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
    cursor_y = draw_quit_and_status(frame, middle, cursor_y, flow, theme, hit_map);

    let card_height = middle
        .y
        .saturating_add(middle.height)
        .saturating_sub(cursor_y);
    if card_height < 3 {
        return (None, base);
    }
    let card_area = Rect::new(middle.x, cursor_y, middle.width, card_height);
    let (cursor, metrics) = draw_step_card(
        frame,
        card_area,
        flow,
        status,
        dragging_scrollbar,
        theme,
        hit_map,
        base.title_row_y,
        base.bottom_row_y,
    );
    (cursor, metrics)
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal helper capturing step card render inputs"
)]
fn draw_step_card(
    frame: &mut Frame<'_>,
    card_area: Rect,
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    dragging_scrollbar: Option<ScrollbarZone>,
    theme: &Theme,
    hit_map: &mut HitMap,
    title_row_y: u16,
    bottom_row_y: u16,
) -> (Option<(u16, u16, usize, usize)>, ScreenRenderMetrics) {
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
    hit_map.push_selection_region(content_area);

    let body = build_step_body(flow, status, content_area, theme);
    let total = body.lines.len();
    let viewport = content_area.height as usize;
    let model_page = flow.current == OnboardingStep::Model && flow.model_picker.is_some();
    let max_scroll = total.saturating_sub(viewport);
    let effective_scroll = if model_page {
        0
    } else {
        flow.scroll.min(max_scroll)
    };
    register_box_line_regions(hit_map, &body.lines, content_area, effective_scroll);
    let visible: Vec<Line<'static>> = body
        .lines
        .iter()
        .skip(effective_scroll)
        .take(viewport)
        .cloned()
        .collect();
    frame.render_widget(Paragraph::new(visible), content_area);

    let scrollbar_metrics = draw_step_scrollbar(
        frame,
        StepScrollbarSpec {
            content_area,
            scrollbar_area,
            model_page,
            model_scroll: body.model_scroll,
            total,
            viewport,
            effective_scroll,
            dragging_scrollbar,
        },
        theme,
        hit_map,
    );
    register_step_hits(
        hit_map,
        StepHitsSpec {
            content_area,
            flow,
            status,
            effective_scroll,
            model_rows: body.model_rows,
            effort_hits: body.effort_hits,
        },
    );
    let cursor = body.rel_cursor.and_then(|(line_index, prefix_cols)| {
        if line_index < effective_scroll {
            return None;
        }
        let row = content_area.y + (line_index - effective_scroll) as u16;
        (row < content_area.y + content_area.height).then_some((
            row,
            content_area.x + body.input_x_offset,
            prefix_cols,
            content_area.width.saturating_sub(body.input_x_offset + 2) as usize,
        ))
    });
    let metrics = ScreenRenderMetrics {
        body_area: content_area,
        scrollbar: scrollbar_metrics,
        title_row_y,
        bottom_row_y,
    };
    (cursor, metrics)
}
