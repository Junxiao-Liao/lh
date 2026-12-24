use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{
    task::{draw_notice_box, render_message_lines},
    tr,
};
use crate::{
    composer::Editor,
    selection::Selection,
    subtask::{flow::SubtaskFlow, strings},
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::{
        HitMap, HitTarget, InlineFieldSpec, OverlayInputMetrics, PanelSpec, PanelTone, ScrollZone,
        ScrollbarZone, draw_inline_field, glyphs, render_section_box, truncate_ellipsis,
        viewport::{LineWindow, LineWindowView, ViewportHit, draw_line_window},
    },
};

pub(super) struct SelectAgentSpec<'a> {
    pub(super) area: Rect,
    pub(super) flow: &'a SubtaskFlow,
    pub(super) selection: &'a Selection,
    pub(super) agents: &'a [lh_core::api::agents::CatalogEntry],
    pub(super) filter_editor: &'a Editor,
    pub(super) theme: &'a Theme,
    pub(super) dragging: bool,
}

pub(super) fn draw_select(
    frame: &mut Frame<'_>,
    spec: &SelectAgentSpec<'_>,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let &SelectAgentSpec {
        area,
        flow,
        selection,
        agents,
        filter_editor,
        theme,
        dragging: _,
    } = spec;
    let search_height = if area.height >= 4 { 3 } else { 1 };
    let search_title = tr(strings::SEARCH_TITLE);
    let search_placeholder = tr(strings::SEARCH_PLACEHOLDER);
    let input = draw_inline_field(
        frame,
        InlineFieldSpec {
            area: Rect::new(area.x, area.y, area.width, search_height),
            title: &search_title,
            prefix: glyphs::FOCUS_GUTTER,
            placeholder: Some(&search_placeholder),
            editor: filter_editor,
            masked: false,
        },
        theme,
        hit_map,
    );
    let notice_height = flow
        .message
        .as_ref()
        .filter(|_| area.height.saturating_sub(search_height) >= 8)
        .map_or(0, |_| 3);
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
    let footer_avail = area.height.saturating_sub(search_height + notice_height) >= 8;
    let selected_detail_lines = if footer_avail {
        selection
            .selected_index()
            .and_then(|idx| agents.get(idx))
            .map_or_default(|agent| {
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
    } else {
        Vec::new()
    };
    let hint_lines: Vec<String> = if footer_avail {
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
    draw_agent_list(
        frame,
        Rect::new(area.x, list_y, area.width, list_height),
        spec,
        hit_map,
    );
    draw_agent_footer(
        frame,
        area,
        list_y.saturating_add(list_height),
        selected_detail_lines,
        hint_lines,
        theme,
    );
    input
}

fn draw_agent_list(
    frame: &mut Frame<'_>,
    list_area: Rect,
    spec: &SelectAgentSpec<'_>,
    hit_map: &mut HitMap,
) {
    let (inner, _) = render_section_box(
        frame,
        list_area,
        &PanelSpec {
            title: Some(&tr(strings::LIST_TITLE)),
            badge: None,
            focused: false,
            tone: PanelTone::Default,
            fill_bg: Some(spec.theme.surface_raised),
        },
        false,
        spec.theme,
    );
    hit_map.push_selection_region(inner);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    if spec.selection.is_empty() {
        render_message_lines(
            frame,
            inner,
            &tr(strings::EMPTY_FILTERED),
            spec.theme.text_muted,
        );
        hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
        return;
    }

    let width = inner.width as usize;
    let visible = spec.selection.visible();
    let mut lines = Vec::new();
    let mut hits = Vec::new();
    let mut selected_line = 0usize;
    for (position, (agent_index, _)) in visible.iter().enumerate() {
        let Some(agent) = spec.agents.get(*agent_index) else {
            continue;
        };
        if position == spec.selection.selected_position() {
            selected_line = lines.len();
        }
        lines.push(agent_header_line(
            agent,
            position == spec.selection.selected_position(),
            width,
            spec.theme,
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
                position == spec.selection.selected_position(),
                width,
                spec.theme,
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
    window.follow_line = spec.flow.scroll_offset.is_none().then_some(selected_line);
    draw_line_window(
        frame,
        inner,
        &window,
        LineWindowView {
            scroll: spec.flow.scroll_offset,
            scroll_zone: ScrollZone::OverlayList,
            scrollbar_zone: ScrollbarZone::OverlayList,
            dragging: spec.dragging,
        },
        hit_map,
        spec.theme,
    );
}

fn draw_agent_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    detail_y: u16,
    selected_detail_lines: Vec<String>,
    hint_lines: Vec<String>,
    theme: &Theme,
) {
    let detail_height = selected_detail_lines.len() as u16;
    if detail_height > 0 {
        let rendered_detail: Vec<Line<'static>> = selected_detail_lines
            .into_iter()
            .map(|line| Line::from(Span::styled(line, Style::default().fg(theme.text))))
            .collect();
        frame.render_widget(
            Paragraph::new(rendered_detail),
            Rect::new(area.x, detail_y, area.width, detail_height),
        );
    }
    let hint_height = hint_lines.len() as u16;
    if hint_height > 0 {
        let rendered_hint: Vec<Line<'static>> = hint_lines
            .into_iter()
            .map(|line| Line::from(Span::styled(line, Style::default().fg(theme.text_muted))))
            .collect();
        frame.render_widget(
            Paragraph::new(rendered_hint),
            Rect::new(
                area.x,
                area.y
                    .saturating_add(area.height.saturating_sub(hint_height)),
                area.width,
                hint_height,
            ),
        );
    }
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
