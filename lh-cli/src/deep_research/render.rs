use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::{
    flow::{DeepResearchFlow, DeepResearchStage},
    strings,
};
use crate::{
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::viewport::{LineWindow, LineWindowView, ViewportHit, draw_line_window},
    ui::{
        HitMap, HitTarget, InlineFieldSpec, KeyHint, OverlayInputMetrics, PanelSpec, PanelTone,
        ScreenFrame, ScreenRenderMetrics, ScrollZone, ScrollbarZone, draw_inline_field, glyphs,
        register_action_bar_keys, render_action_bar_with_hits, render_screen_with_metrics_hits,
        render_section_box, truncate_ellipsis,
    },
};

pub struct DeepResearchOverlayRender {
    pub input: Option<OverlayInputMetrics>,
    pub screen: ScreenRenderMetrics,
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

pub fn draw_deep_research_screen(
    frame: &mut Frame,
    area: Rect,
    flow: &DeepResearchFlow,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> DeepResearchOverlayRender {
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
    let (step, selected_depth) = match &flow.stage {
        DeepResearchStage::SelectDepth { .. } => (tr(strings::STEP_DEPTH), None),
        DeepResearchStage::EnterQuestion { depth, .. } => {
            (tr(strings::STEP_QUESTION), Some(depth.as_str()))
        }
    };
    let right_chips = selected_depth
        .map(|depth| {
            vec![Span::styled(
                format!(" {depth} "),
                Style::default()
                    .fg(theme.pill_active_fg)
                    .bg(theme.pill_active_bg)
                    .add_modifier(Modifier::BOLD),
            )]
        })
        .unwrap_or_default();
    let title = tr(strings::DEEP_RESEARCH_TITLE);
    let no_web_tools = tr(strings::NO_WEB_TOOLS);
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
        return DeepResearchOverlayRender {
            input: None,
            screen: metrics,
        };
    }
    match &flow.stage {
        DeepResearchStage::SelectDepth { selection, depths } => {
            let warning_height = if !flow.web_tools_available && body.height >= 12 {
                4
            } else {
                0
            };
            if warning_height > 0 {
                let warning_area = Rect::new(body.x, body.y, body.width, warning_height);
                let (warning_inner, _) = render_section_box(
                    frame,
                    warning_area,
                    &PanelSpec {
                        title: None,
                        badge: None,
                        focused: false,
                        tone: PanelTone::Warning,
                        fill_bg: Some(theme.surface_raised),
                    },
                    false,
                    theme,
                );
                hit_map.push_selection_region(warning_inner);
                let warning_lines: Vec<Line<'static>> = wrap_line(
                    &no_web_tools,
                    warning_inner.width.saturating_sub(1) as usize,
                )
                .into_iter()
                .map(|line| Line::from(Span::styled(line, Style::default().fg(theme.warning))))
                .collect();
                frame.render_widget(Paragraph::new(warning_lines), warning_inner);
            }
            let selected_detail_lines: Vec<String> = if body.height >= 8 {
                selection
                    .selected_index()
                    .and_then(|idx| depths.get(idx))
                    .map(|depth| {
                        wrap_line(&strings::depth_label(*depth), body.width.max(1) as usize)
                            .into_iter()
                            .take(2)
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let hint_lines: Vec<String> = if body.height >= 8 {
                wrap_line(&strings::select_depth_hint(), body.width.max(1) as usize)
                    .into_iter()
                    .take(2)
                    .collect()
            } else {
                Vec::new()
            };
            let detail_height = selected_detail_lines.len() as u16;
            let hint_height = hint_lines.len() as u16;
            let list_y = body.y.saturating_add(warning_height);
            let list_height = body
                .height
                .saturating_sub(warning_height + detail_height + hint_height);
            draw_depths(
                frame,
                DepthListSpec {
                    area: Rect::new(body.x, list_y, body.width, list_height),
                    flow,
                    selected: selection.selected_position(),
                    depths,
                    dragging,
                },
                theme,
                hit_map,
            );
            if detail_height > 0 {
                let rendered_detail: Vec<Line<'static>> = selected_detail_lines
                    .into_iter()
                    .map(|line| Line::from(Span::styled(line, Style::default().fg(theme.text))))
                    .collect();
                frame.render_widget(
                    Paragraph::new(rendered_detail),
                    Rect::new(
                        body.x,
                        list_y.saturating_add(list_height),
                        body.width,
                        detail_height,
                    ),
                );
            }
            if hint_height > 0 {
                let rendered_hint: Vec<Line<'static>> = hint_lines
                    .into_iter()
                    .map(|line| {
                        Line::from(Span::styled(line, Style::default().fg(theme.text_muted)))
                    })
                    .collect();
                frame.render_widget(
                    Paragraph::new(rendered_hint),
                    Rect::new(
                        body.x,
                        body.y.saturating_add(body.height.saturating_sub(hint_height)),
                        body.width,
                        hint_height,
                    ),
                );
            }
            DeepResearchOverlayRender {
                input: None,
                screen: metrics,
            }
        }
        DeepResearchStage::EnterQuestion { editor, .. } => {
            let input = draw_question(frame, body, flow, editor, theme, hit_map);
            DeepResearchOverlayRender {
                input,
                screen: metrics,
            }
        }
    }
}

fn hint_pairs(flow: &DeepResearchFlow) -> Vec<(&'static str, String)> {
    match &flow.stage {
        DeepResearchStage::SelectDepth { depths, .. } => {
            let mut hints = vec![("↑↓", tr(strings::HINT_CHOOSE))];
            if !depths.is_empty() {
                hints.push(("enter", tr(strings::HINT_SELECT)));
            }
            hints.push(("esc", tr(strings::HINT_CLOSE)));
            hints
        }
        DeepResearchStage::EnterQuestion { .. } => vec![
            ("enter", tr(strings::HINT_START)),
            ("esc", tr(strings::HINT_BACK)),
        ],
    }
}

struct DepthListSpec<'a> {
    area: Rect,
    flow: &'a DeepResearchFlow,
    selected: usize,
    depths: &'a [lh_core::api::deep_research::DeepResearchDepth],
    dragging: bool,
}

fn draw_depths(
    frame: &mut Frame,
    spec: DepthListSpec<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    let DepthListSpec {
        area,
        flow,
        selected,
        depths,
        dragging,
    } = spec;
    if area.height < 3 || area.width < 12 {
        return;
    }
    let (inner, _) = render_section_box(
        frame,
        area,
        &PanelSpec {
            title: Some(&tr(strings::DEPTHS_TITLE)),
            badge: None,
            focused: true,
            tone: PanelTone::Default,
            fill_bg: Some(theme.surface_raised),
        },
        false,
        theme,
    );
    hit_map.push_selection_region(inner);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let width = inner.width as usize;
    let mut lines = Vec::new();
    let mut hits = Vec::new();
    for (index, depth) in depths.iter().enumerate() {
        lines.push(depth_line(*depth, index == selected, width, theme));
        hits.push(ViewportHit {
            line: index,
            start_col: 0,
            end_col: width,
            target: HitTarget::DeepResearchRow(index),
        });
    }
    let mut window = LineWindow::new(lines);
    window.hits = hits;
    window.follow_line = flow.scroll_offset.is_none().then_some(selected);
    draw_line_window(
        frame,
        inner,
        &window,
        LineWindowView {
            scroll: flow.scroll_offset,
            scroll_zone: ScrollZone::OverlayList,
            scrollbar_zone: ScrollbarZone::OverlayList,
            dragging,
        },
        hit_map,
        theme,
    );
}

fn depth_line(
    depth: lh_core::api::deep_research::DeepResearchDepth,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let profile = lh_core::api::deep_research::DepthProfile::for_depth(depth);
    let name_width = (width / 4).clamp(6, 12);
    let shape_width = (width / 3).clamp(8, 20);
    let name = truncate_ellipsis(depth.as_str(), name_width);
    let shape = truncate_ellipsis(profile.output_shape, shape_width);
    let budget = tr_replace(
        strings::ROUNDS_TOKENS,
        &[
            ("%{rounds}", profile.max_rounds.to_string()),
            ("%{tokens}", profile.token_budget.to_string()),
        ],
    );
    let gutter = if focused {
        glyphs::FOCUS_GUTTER
    } else {
        glyphs::EMPTY_GUTTER
    };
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
            format!("{name:<name_width$}"),
            Style::default()
                .fg(if focused {
                    theme.text_strong
                } else {
                    theme.accent
                })
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("{shape:<shape_width$}"),
            Style::default().fg(theme.text_muted),
        ),
        Span::styled(
            truncate_ellipsis(
                &budget,
                width.saturating_sub(name_width + shape_width + 4).max(1),
            ),
            Style::default().fg(theme.text_faint),
        ),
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

fn draw_question(
    frame: &mut Frame,
    area: Rect,
    flow: &DeepResearchFlow,
    editor: &crate::composer::Editor,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let input_height = if area.height >= 3 { 3 } else { 1 };
    let title = tr(strings::QUESTION_TITLE);
    let placeholder = tr(strings::QUESTION_PLACEHOLDER);
    let input = draw_inline_field(
        frame,
        InlineFieldSpec {
            area: Rect::new(area.x, area.y, area.width, input_height),
            title: &title,
            prefix: glyphs::FOCUS_GUTTER,
            placeholder: Some(&placeholder),
            editor,
            masked: false,
        },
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
        let text = wrap_line(message, inner.width as usize)
            .into_iter()
            .take(inner.height as usize)
            .map(|line| Line::from(Span::styled(line, Style::default().fg(theme.warning))))
            .collect::<Vec<_>>();
        frame.render_widget(Paragraph::new(text), inner);
        y = y.saturating_add(warning_area.height);
        remaining = remaining.saturating_sub(warning_area.height);
    }
    if remaining > 0 {
        let hint = strings::question_hint(match &flow.stage {
            DeepResearchStage::EnterQuestion { depth, .. } => depth.as_str(),
            _ => "",
        });
        let wrapped: Vec<Line<'static>> = wrap_line(&hint, area.width.max(1) as usize)
            .into_iter()
            .take(remaining as usize)
            .map(|line| Line::from(Span::styled(line, Style::default().fg(theme.text_muted))))
            .collect();
        let height = wrapped.len() as u16;
        frame.render_widget(Paragraph::new(wrapped), Rect::new(area.x, y, area.width, height));
    }
    input
}
