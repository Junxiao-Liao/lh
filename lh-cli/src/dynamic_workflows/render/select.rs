use lh_core::api::dynamic_workflows::{DynamicWorkflowFile, DynamicWorkflowOrigin};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{
    args::{draw_notice_box, render_wrapped_lines},
    tr,
};
use crate::{
    composer::Editor,
    dynamic_workflows::{flow::DynamicWorkflowFlow, strings},
    selection::Selection,
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::{
        HitMap, HitTarget, InlineFieldSpec, OverlayInputMetrics, PanelSpec, PanelTone, ScrollZone,
        ScrollbarZone, draw_inline_field, glyphs, render_section_box, truncate_ellipsis,
        viewport::{LineWindow, LineWindowView, ViewportHit, draw_line_window},
    },
};

pub(super) struct SelectWorkflowSpec<'a> {
    pub(super) area: Rect,
    pub(super) flow: &'a DynamicWorkflowFlow,
    pub(super) selection: &'a Selection,
    pub(super) files: &'a [DynamicWorkflowFile],
    pub(super) filter_editor: &'a Editor,
    pub(super) dragging: bool,
}

pub(super) fn draw_select(
    frame: &mut Frame<'_>,
    spec: &SelectWorkflowSpec<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let &SelectWorkflowSpec {
        area,
        flow,
        selection,
        files,
        filter_editor,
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
            .and_then(|idx| files.get(idx))
            .map_or_default(|file| {
                wrap_line(
                    &format!("{}  {}", file.name, file.path.display()),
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
    draw_workflow_list(
        frame,
        Rect::new(area.x, list_y, area.width, list_height),
        spec,
        theme,
        hit_map,
    );
    draw_select_footer(
        frame,
        area,
        list_y.saturating_add(list_height),
        selected_detail_lines,
        hint_lines,
        theme,
    );
    input
}

fn draw_workflow_list(
    frame: &mut Frame<'_>,
    list_area: Rect,
    spec: &SelectWorkflowSpec<'_>,
    theme: &Theme,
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
            fill_bg: Some(theme.surface_raised),
        },
        false,
        theme,
    );
    hit_map.push_selection_region(inner);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    if spec.selection.is_empty() {
        let text = if spec.selection.total_len() == 0 {
            strings::empty_message()
        } else {
            tr(strings::EMPTY_FILTERED)
        };
        render_wrapped_lines(frame, inner, &text, theme.text_muted);
        hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
        return;
    }
    let width = inner.width as usize;
    let visible = spec.selection.visible();
    let mut lines = Vec::new();
    let mut hits = Vec::new();
    for (position, (file_index, _)) in visible.iter().enumerate() {
        let Some(file) = spec.files.get(*file_index) else {
            continue;
        };
        lines.push(dynamic_workflow_line(
            file,
            position == spec.selection.selected_position(),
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
    window.follow_line = spec
        .flow
        .scroll_offset
        .is_none()
        .then_some(spec.selection.selected_position());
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
        theme,
    );
}

fn draw_select_footer(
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

fn dynamic_workflow_line(
    file: &DynamicWorkflowFile,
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
        DynamicWorkflowOrigin::Project => (tr(strings::ORIGIN_PROJECT), theme.accent),
        DynamicWorkflowOrigin::User => (tr(strings::ORIGIN_USER), theme.text_muted),
        DynamicWorkflowOrigin::Model => (tr(strings::ORIGIN_BUILTIN), theme.success),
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
