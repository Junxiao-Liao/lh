use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};

use super::tr;
use crate::{
    composer::Editor,
    dynamic_workflows::{flow::DynamicWorkflowFlow, strings},
    theme::Theme,
    transcript::wrap_line,
    ui::{
        HitMap, InlineFieldSpec, OverlayInputMetrics, PanelSpec, PanelTone, draw_inline_field,
        glyphs, render_section_box,
    },
};

pub(super) struct ArgumentsDrawSpec<'a> {
    pub(super) area: Rect,
    pub(super) flow: &'a DynamicWorkflowFlow,
    pub(super) name: &'a str,
    pub(super) editor: &'a Editor,
}

pub(super) fn draw_arguments(
    frame: &mut Frame<'_>,
    spec: &ArgumentsDrawSpec<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let area = spec.area;
    let flow = spec.flow;
    let name = spec.name;
    let editor = spec.editor;
    let input_height = if area.height >= 3 { 3 } else { 1 };
    let title = tr(strings::ARGUMENTS_TITLE);
    let placeholder = tr(strings::ARGUMENTS_PLACEHOLDER);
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
        render_wrapped_lines(frame, inner, message, theme.warning);
        y = y.saturating_add(warning_area.height);
        remaining = remaining.saturating_sub(warning_area.height);
    }
    if remaining > 0 {
        let wrapped: Vec<Line<'static>> =
            wrap_line(&strings::args_hint(name), area.width.max(1) as usize)
                .into_iter()
                .take(remaining as usize)
                .map(|line| Line::from(Span::styled(line, Style::default().fg(theme.text_muted))))
                .collect();
        let height = wrapped.len() as u16;
        frame.render_widget(
            Paragraph::new(wrapped),
            Rect::new(area.x, y, area.width, height),
        );
    }
    input
}

pub(super) fn draw_notice_box(
    frame: &mut Frame<'_>,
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
    render_wrapped_lines(frame, inner, message, theme.warning);
}

pub(super) fn render_wrapped_lines(
    frame: &mut Frame<'_>,
    area: Rect,
    text: &str,
    color: ratatui::style::Color,
) {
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
