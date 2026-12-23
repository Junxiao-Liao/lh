use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::{
    flow::{SubtaskFlow, SubtaskStage},
    strings,
};
use crate::{
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::viewport::{LineWindow, ViewportHit, draw_line_window},
    ui::{
        HitMap, HitTarget, KeyHint, OverlayInputMetrics, PanelSpec, PanelTone, ScreenFrame,
        ScreenRenderMetrics, ScrollZone, ScrollbarZone, draw_inline_field, glyphs,
        register_action_bar_keys, render_action_bar_with_hits, render_screen_with_metrics_hits,
        render_section_box, truncate_ellipsis,
    },
};

pub struct SubtaskOverlayRender {
    pub input: Option<OverlayInputMetrics>,
    pub screen: ScreenRenderMetrics,
}

fn tr(key: &str) -> String {
    t!(key).to_string()
}

pub fn draw_subtask_screen(
    frame: &mut Frame,
    area: Rect,
    flow: &SubtaskFlow,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> SubtaskOverlayRender {
    let width = area.width as usize;
    let hint_pairs = hint_pairs(flow);
    let hints: Vec<KeyHint> = hint_pairs
        .iter()
        .map(|(key, label)| KeyHint {
            key,
            label: label.as_str(),
        })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, width, theme);
    let (step, selected_agent) = match &flow.stage {
        SubtaskStage::SelectAgent { .. } => (tr(strings::STEP_SELECT), None),
        SubtaskStage::EnterTask { agent, .. } => (tr(strings::STEP_TASK), Some(agent.clone())),
    };
    let right_chips = selected_agent
        .map(|agent| {
            vec![Span::styled(
                format!(" {agent} "),
                Style::default()
                    .fg(theme.pill_active_fg)
                    .bg(theme.pill_active_bg)
                    .add_modifier(Modifier::BOLD),
            )]
        })
        .unwrap_or_default();
    let title = tr(strings::SUBTASK_TITLE);
    let metrics = render_screen_with_metrics_hits(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &[title.as_str(), step.as_str()],
            right_chips,
            body: Vec::new(),
            callout: None,
            bottom_line: action_bar.line.clone(),
            scroll: 0,
        },
        theme,
        hit_map,
    );
    register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
    let body = metrics.body_area;
    if body.width == 0 || body.height == 0 {
        return SubtaskOverlayRender {
            input: None,
            screen: metrics,
        };
    }
    match &flow.stage {
        SubtaskStage::SelectAgent {
            selection,
            agents,
            filter_editor,
        } => {
            let input = draw_select(
                frame,
                body,
                flow,
                selection,
                agents,
                filter_editor,
                theme,
                hit_map,
                dragging,
            );
            SubtaskOverlayRender {
                input,
                screen: metrics,
            }
        }
        SubtaskStage::EnterTask { agent, editor, .. } => {
            let input = draw_task(frame, body, flow, agent, editor, theme, hit_map);
            SubtaskOverlayRender {
                input,
                screen: metrics,
            }
        }
    }
}

fn hint_pairs(flow: &SubtaskFlow) -> Vec<(&'static str, String)> {
    match &flow.stage {
        SubtaskStage::SelectAgent { selection, .. } => {
            let mut hints = vec![("↑↓", tr(strings::HINT_CHOOSE))];
            if !selection.is_empty() {
                hints.push(("enter", tr(strings::HINT_SELECT)));
            }
            hints.push(("esc", tr(strings::HINT_CLOSE)));
            hints
        }
        SubtaskStage::EnterTask { .. } => vec![
            ("enter", tr(strings::HINT_LAUNCH)),
            ("esc", tr(strings::HINT_BACK)),
        ],
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_select(
    frame: &mut Frame,
    area: Rect,
    flow: &SubtaskFlow,
    selection: &crate::selection::Selection,
    agents: &[lh_core::api::agents::CatalogEntry],
    filter_editor: &crate::composer::Editor,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> Option<OverlayInputMetrics> {
    let search_height = if area.height >= 4 { 3 } else { 1 };
    let input = draw_inline_field(
        frame,
        Rect::new(area.x, area.y, area.width, search_height),
        &tr(strings::SEARCH_TITLE),
        glyphs::FOCUS_GUTTER,
        Some(&tr(strings::SEARCH_PLACEHOLDER)),
        filter_editor,
        false,
        theme,
        hit_map,
    );
    let notice_height = flow
        .message
        .as_ref()
        .filter(|_| area.height.saturating_sub(search_height) >= 8)
        .map(|_| 3)
        .unwrap_or(0);
    if notice_height > 0
        && let Some(message) = &flow.message
    {
        draw_notice_box(
            frame,
            Rect::new(
                area.x,
                area.y.saturating_add(search_height),
                area.width,
                notice_height,
            ),
            message,
            theme,
            hit_map,
        );
    }
    let selected_detail_lines: Vec<String> = if area.height.saturating_sub(search_height + notice_height) >= 8 {
        selection
            .selected_index()
            .and_then(|idx| agents.get(idx))
            .map(|agent| {
                let runner = match &agent.model {
                    Some(model) => model.clone(),
                    None => tr(strings::NO_MODEL),
                };
                wrap_line(
                    &format!("{} ({})  {runner}", agent.name, agent.access.as_str()),
                    area.width.max(1) as usize,
                )
                .into_iter()
                .take(2)
                .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let hint_lines: Vec<String> = if area.height.saturating_sub(search_height + notice_height) >= 8 {
        wrap_line(&strings::agent_hint(), area.width.max(1) as usize)
            .into_iter()
            .take(2)
            .collect()
    } else {
        Vec::new()
    };
    let detail_height = selected_detail_lines.len() as u16;
    let hint_height = hint_lines.len() as u16;
    let list_y = area.y.saturating_add(search_height + notice_height);
    let list_height = area
        .height
        .saturating_sub(search_height + notice_height + detail_height + hint_height);
    if list_height < 3 || area.width < 12 {
        return input;
    }
    let list_area = Rect::new(area.x, list_y, area.width, list_height);
    let (inner, _) = render_section_box(
        frame,
        list_area,
        &PanelSpec {
            title: Some(&tr(strings::LIST_TITLE)),
            badge: None,
            focused: false,
            tone: PanelTone::Default,
            fill_bg: Some(theme.surface_raised),
        },
        false,
        theme,
    );
    hit_map.push_selection_region(inner);
    if inner.width == 0 || inner.height == 0 {
        return input;
    }
    if selection.is_empty() {
        render_message_lines(frame, inner, &tr(strings::EMPTY_FILTERED), theme.text_muted);
        hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
        return input;
    }

    let width = inner.width as usize;
    let visible = selection.visible();
    let mut lines = Vec::new();
    let mut hits = Vec::new();
    let mut selected_line = 0usize;
    for (position, (agent_index, _)) in visible.iter().enumerate() {
        let Some(agent) = agents.get(*agent_index) else {
            continue;
        };
        if position == selection.selected_position() {
            selected_line = lines.len();
        }
        lines.push(agent_header_line(
            agent,
            position == selection.selected_position(),
            width,
            theme,
        ));
        hits.push(ViewportHit {
            line: lines.len() - 1,
            start_col: 0,
            end_col: width,
            target: HitTarget::SubtaskRow(position),
        });
        let description_width = width.saturating_sub(4).max(1);
        for wrapped in wrap_line(&agent.description, description_width) {
            lines.push(agent_description_line(
                wrapped,
                position == selection.selected_position(),
                width,
                theme,
            ));
            hits.push(ViewportHit {
                line: lines.len() - 1,
                start_col: 0,
                end_col: width,
                target: HitTarget::SubtaskRow(position),
            });
        }
    }
    let mut window = LineWindow::new(lines);
    window.hits = hits;
    window.follow_line = flow.scroll_offset.is_none().then_some(selected_line);
    draw_line_window(
        frame,
        inner,
        &window,
        flow.scroll_offset,
        ScrollZone::OverlayList,
        ScrollbarZone::OverlayList,
        hit_map,
        dragging,
        theme,
    );
    if detail_height > 0 {
        let rendered_detail: Vec<Line<'static>> = selected_detail_lines
            .into_iter()
            .map(|line| Line::from(Span::styled(line, Style::default().fg(theme.text))))
            .collect();
        frame.render_widget(
            Paragraph::new(rendered_detail),
            Rect::new(
                area.x,
                list_y.saturating_add(list_height),
                area.width,
                detail_height,
            ),
        );
    }
    if hint_height > 0 {
        let rendered_hint: Vec<Line<'static>> = hint_lines
            .into_iter()
            .map(|line| Line::from(Span::styled(line, Style::default().fg(theme.text_muted))))
            .collect();
        frame.render_widget(
            Paragraph::new(rendered_hint),
            Rect::new(
                area.x,
                area.y.saturating_add(area.height.saturating_sub(hint_height)),
                area.width,
                hint_height,
            ),
        );
    }
    input
}

fn agent_description_line(
    wrapped: String,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let mut spans = vec![
        Span::raw(glyphs::EMPTY_GUTTER),
        Span::raw(glyphs::EMPTY_GUTTER),
        Span::styled(wrapped, Style::default().fg(theme.text_muted)),
    ];
    if focused {
        for span in &mut spans {
            span.style = span.style.patch(Style::default().bg(theme.row_focus_bg));
        }
        let used: usize = spans
            .iter()
            .map(|span| display_width(span.content.as_ref()))
            .sum();
        if used < width {
            spans.push(Span::styled(
                " ".repeat(width - used),
                Style::default().bg(theme.row_focus_bg),
            ));
        }
    }
    Line::from(spans)
}

fn agent_header_line(
    agent: &lh_core::api::agents::CatalogEntry,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let gutter = if focused {
        glyphs::FOCUS_GUTTER
    } else {
        glyphs::EMPTY_GUTTER
    };
    let runner = match &agent.model {
        Some(model) => model.clone(),
        None => tr(strings::NO_MODEL),
    };
    let access = format!(" {} ", agent.access.as_str());
    let disabled_badge = if !agent.enabled {
        format!(" {}", tr(strings::DISABLED_BADGE))
    } else {
        String::new()
    };
    let fixed = display_width(gutter) + display_width(&access) + display_width(&disabled_badge) + 3;
    let body_budget = width.saturating_sub(fixed).max(2);
    let name_width = display_width(&agent.name);
    let runner_width = display_width(&runner);
    let name_budget = if name_width + runner_width <= body_budget {
        name_width
    } else {
        (body_budget / 2).max(1)
    };
    let runner_budget = body_budget.saturating_sub(name_budget).max(1);
    let mut spans = vec![
        Span::styled(
            gutter,
            if focused {
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            },
        ),
        Span::styled(
            truncate_ellipsis(&agent.name, name_budget),
            Style::default()
                .fg(if focused {
                    theme.text_strong
                } else {
                    theme.accent
                })
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            access,
            Style::default().fg(theme.text_muted).bg(theme.surface),
        ),
        Span::raw(" "),
        Span::styled(
            truncate_ellipsis(&runner, runner_budget),
            Style::default().fg(theme.text_faint),
        ),
    ];
    if !agent.enabled {
        spans.push(Span::raw(" "));
        spans.push(Span::styled(
            tr(strings::DISABLED_BADGE),
            Style::default().fg(theme.warning),
        ));
    }
    if focused {
        for span in &mut spans {
            span.style = span.style.patch(Style::default().bg(theme.row_focus_bg));
        }
        let used: usize = spans
            .iter()
            .map(|span| display_width(span.content.as_ref()))
            .sum();
        if used < width {
            spans.push(Span::styled(
                " ".repeat(width - used),
                Style::default().bg(theme.row_focus_bg),
            ));
        }
    }
    Line::from(spans)
}

fn draw_task(
    frame: &mut Frame,
    area: Rect,
    flow: &SubtaskFlow,
    agent: &str,
    editor: &crate::composer::Editor,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let input_height = if area.height >= 3 { 3 } else { 1 };
    let input = draw_inline_field(
        frame,
        Rect::new(area.x, area.y, area.width, input_height),
        &tr(strings::TASK_TITLE),
        glyphs::FOCUS_GUTTER,
        Some(&tr(strings::TASK_PLACEHOLDER)),
        editor,
        false,
        theme,
        hit_map,
    );
    let mut y = area.y.saturating_add(input_height);
    let mut remaining = area.height.saturating_sub(input_height);
    if remaining >= 3
        && let Some(message) = &flow.message
    {
        let warning_area = Rect::new(area.x, y, area.width, 3.min(remaining));
        let (inner, _) = render_section_box(
            frame,
            warning_area,
            &PanelSpec {
                title: Some(&tr(strings::WARNING_TITLE)),
                badge: None,
                focused: false,
                tone: PanelTone::Warning,
                fill_bg: Some(theme.surface_raised),
            },
            false,
            theme,
        );
        hit_map.push_selection_region(inner);
        render_message_lines(frame, inner, message, theme.warning);
        y = y.saturating_add(warning_area.height);
        remaining = remaining.saturating_sub(warning_area.height);
    }
    if remaining > 0 {
        let wrapped: Vec<Line<'static>> = wrap_line(&strings::task_hint(agent), area.width.max(1) as usize)
            .into_iter()
            .take(remaining as usize)
            .map(|line| Line::from(Span::styled(line, Style::default().fg(theme.text_muted))))
            .collect();
        let height = wrapped.len() as u16;
        frame.render_widget(Paragraph::new(wrapped), Rect::new(area.x, y, area.width, height));
    }
    input
}

fn draw_notice_box(
    frame: &mut Frame,
    area: Rect,
    message: &str,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let (inner, _) = render_section_box(
        frame,
        area,
        &PanelSpec {
            title: Some(&tr(strings::WARNING_TITLE)),
            badge: None,
            focused: false,
            tone: PanelTone::Warning,
            fill_bg: Some(theme.surface_raised),
        },
        false,
        theme,
    );
    hit_map.push_selection_region(inner);
    render_message_lines(frame, inner, message, theme.warning);
}

fn render_message_lines(frame: &mut Frame, area: Rect, text: &str, color: ratatui::style::Color) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let lines = wrap_line(text, area.width as usize)
        .into_iter()
        .take(area.height as usize)
        .map(|line| Line::from(Span::styled(line, Style::default().fg(color))))
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(lines), area);
}
