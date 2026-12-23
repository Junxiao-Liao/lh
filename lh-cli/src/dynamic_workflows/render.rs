use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::{
    flow::{DynamicWorkflowFlow, DynamicWorkflowStage},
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

pub struct DynamicWorkflowOverlayRender {
    pub input: Option<OverlayInputMetrics>,
    pub screen: ScreenRenderMetrics,
}

fn tr(key: &str) -> String {
    t!(key).to_string()
}

pub fn draw_dynamic_workflow_screen(
    frame: &mut Frame,
    area: Rect,
    flow: &DynamicWorkflowFlow,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> DynamicWorkflowOverlayRender {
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
    let (step, selected_name) = match &flow.stage {
        DynamicWorkflowStage::SelectDynamicWorkflow { .. } => (tr(strings::STEP_SELECT), None),
        DynamicWorkflowStage::EnterArguments { file, .. } => {
            (tr(strings::STEP_ARGUMENTS), Some(file.name.clone()))
        }
    };
    let right_chips = selected_name
        .map(|name| {
            vec![Span::styled(
                format!(" {name} "),
                Style::default()
                    .fg(theme.pill_active_fg)
                    .bg(theme.pill_active_bg)
                    .add_modifier(Modifier::BOLD),
            )]
        })
        .unwrap_or_default();
    let title = tr(strings::DYNAMIC_WORKFLOW_TITLE);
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
        return DynamicWorkflowOverlayRender {
            input: None,
            screen: metrics,
        };
    }
    match &flow.stage {
        DynamicWorkflowStage::SelectDynamicWorkflow {
            selection,
            files,
            filter_editor,
        } => {
            let input = draw_select(
                frame,
                body,
                flow,
                selection,
                files,
                filter_editor,
                theme,
                hit_map,
                dragging,
            );
            DynamicWorkflowOverlayRender {
                input,
                screen: metrics,
            }
        }
        DynamicWorkflowStage::EnterArguments { file, editor } => {
            let input = draw_arguments(frame, body, flow, &file.name, editor, theme, hit_map);
            DynamicWorkflowOverlayRender {
                input,
                screen: metrics,
            }
        }
    }
}

fn hint_pairs(flow: &DynamicWorkflowFlow) -> Vec<(&'static str, String)> {
    match &flow.stage {
        DynamicWorkflowStage::SelectDynamicWorkflow { selection, .. } => {
            let mut hints = vec![("↑↓", tr(strings::HINT_CHOOSE))];
            if !selection.is_empty() {
                hints.push(("enter", tr(strings::HINT_SELECT)));
            }
            hints.push(("esc", tr(strings::HINT_CLOSE)));
            hints
        }
        DynamicWorkflowStage::EnterArguments { .. } => vec![
            ("enter", tr(strings::HINT_RUN)),
            ("esc", tr(strings::HINT_BACK)),
        ],
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_select(
    frame: &mut Frame,
    area: Rect,
    flow: &DynamicWorkflowFlow,
    selection: &crate::selection::Selection,
    files: &[lh_core::api::dynamic_workflows::DynamicWorkflowFile],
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
            .and_then(|idx| files.get(idx))
            .map(|file| {
                wrap_line(
                    &format!("{}  {}", file.name, file.path.display()),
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
        wrap_line(&strings::select_hint(), area.width.max(1) as usize)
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
        let text = if selection.total_len() == 0 {
            strings::empty_message()
        } else {
            tr(strings::EMPTY_FILTERED)
        };
        render_wrapped_lines(frame, inner, &text, theme.text_muted, theme);
        hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
        return input;
    }
    let width = inner.width as usize;
    let visible = selection.visible();
    let mut lines = Vec::new();
    let mut hits = Vec::new();
    for (position, (file_index, _)) in visible.iter().enumerate() {
        let Some(file) = files.get(*file_index) else {
            continue;
        };
        lines.push(dynamic_workflow_line(
            file,
            position == selection.selected_position(),
            width,
            theme,
        ));
        hits.push(ViewportHit {
            line: position,
            start_col: 0,
            end_col: width,
            target: HitTarget::DynamicWorkflowRow(position),
        });
    }
    let mut window = LineWindow::new(lines);
    window.hits = hits;
    window.follow_line = flow
        .scroll_offset
        .is_none()
        .then_some(selection.selected_position());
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

fn dynamic_workflow_line(
    file: &lh_core::api::dynamic_workflows::DynamicWorkflowFile,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let gutter = if focused {
        glyphs::FOCUS_GUTTER
    } else {
        glyphs::EMPTY_GUTTER
    };
    let (origin, origin_color) = match file.origin {
        lh_core::api::dynamic_workflows::DynamicWorkflowOrigin::Project => (tr(strings::ORIGIN_PROJECT), theme.accent),
        lh_core::api::dynamic_workflows::DynamicWorkflowOrigin::User => (tr(strings::ORIGIN_USER), theme.text_muted),
        lh_core::api::dynamic_workflows::DynamicWorkflowOrigin::Model => (tr(strings::ORIGIN_BUILTIN), theme.success),
    };
    let origin_text = format!(" {origin} ");
    let name_budget = width
        .saturating_sub(display_width(gutter) + display_width(&origin_text) + 3)
        .max(1);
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
            truncate_ellipsis(&file.name, name_budget),
            Style::default()
                .fg(if focused {
                    theme.text_strong
                } else {
                    theme.text
                })
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            origin_text,
            Style::default()
                .fg(origin_color)
                .bg(theme.surface)
                .add_modifier(Modifier::BOLD),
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

fn draw_arguments(
    frame: &mut Frame,
    area: Rect,
    flow: &DynamicWorkflowFlow,
    name: &str,
    editor: &crate::composer::Editor,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let input_height = if area.height >= 3 { 3 } else { 1 };
    let input = draw_inline_field(
        frame,
        Rect::new(area.x, area.y, area.width, input_height),
        &tr(strings::ARGUMENTS_TITLE),
        glyphs::FOCUS_GUTTER,
        Some(&tr(strings::ARGUMENTS_PLACEHOLDER)),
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
        render_wrapped_lines(frame, inner, message, theme.warning, theme);
        y = y.saturating_add(warning_area.height);
        remaining = remaining.saturating_sub(warning_area.height);
    }
    if remaining > 0 {
        let wrapped: Vec<Line<'static>> = wrap_line(&strings::args_hint(name), area.width.max(1) as usize)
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
    render_wrapped_lines(frame, inner, message, theme.warning, theme);
}

fn render_wrapped_lines(
    frame: &mut Frame,
    area: Rect,
    text: &str,
    color: ratatui::style::Color,
    theme: &Theme,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let lines = wrap_line(text, area.width as usize)
        .into_iter()
        .take(area.height as usize)
        .map(|line| Line::from(Span::styled(line, Style::default().fg(color))))
        .collect::<Vec<_>>();
    let _ = theme;
    frame.render_widget(Paragraph::new(lines), area);
}
