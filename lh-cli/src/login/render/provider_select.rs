use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{
    stages::{draw_notice_box, render_text_lines},
    tr,
};
use crate::{
    composer::Editor,
    login::{
        ProviderChoice,
        flow::{LoginFlow, add_custom_provider_row},
        strings,
    },
    selection::Selection,
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::{
        HitMap, HitTarget, InlineFieldSpec, OverlayInputMetrics, PanelSpec, PanelTone, ScrollZone,
        ScrollbarZone, draw_inline_field, glyphs, render_section_box, truncate_ellipsis,
        viewport::{LineWindow, LineWindowView, ViewportHit, draw_line_window},
    },
};

pub(super) struct ProviderSelectSpec<'a> {
    pub(super) area: Rect,
    pub(super) flow: &'a LoginFlow,
    pub(super) selection: &'a Selection,
    pub(super) choices: &'a [ProviderChoice],
    pub(super) filter_editor: &'a Editor,
    pub(super) theme: &'a Theme,
    pub(super) dragging: bool,
}

pub(super) fn draw_provider_select(
    frame: &mut Frame<'_>,
    spec: &ProviderSelectSpec<'_>,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let ProviderSelectSpec {
        area,
        flow,
        filter_editor,
        theme,
        ..
    } = *spec;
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
        .filter(|_| area.height.saturating_sub(search_height) >= 7)
        .map_or(0, |message| {
            (wrap_line(message, area.width.saturating_sub(4) as usize).len() + 2)
                .min(5)
                .min(area.height.saturating_sub(search_height + 3) as usize) as u16
        });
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
            flow.message_is_error,
            theme,
            hit_map,
        );
    }
    let detail_lines = provider_detail_lines(spec, search_height, notice_height);
    let detail_height = detail_lines.len() as u16;
    let list_y = area.y.saturating_add(search_height + notice_height);
    let list_height = area
        .height
        .saturating_sub(search_height + notice_height + detail_height);
    if list_height < 3 || area.width < 12 {
        return input;
    }
    let list_area = Rect::new(area.x, list_y, area.width, list_height);
    draw_provider_list(frame, list_area, spec, hit_map);
    if detail_height > 0 {
        let rendered_detail: Vec<Line<'static>> = detail_lines
            .into_iter()
            .map(|line| Line::from(Span::styled(line, Style::default().fg(theme.text_muted))))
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
    input
}

fn provider_detail_lines(
    spec: &ProviderSelectSpec<'_>,
    search_height: u16,
    notice_height: u16,
) -> Vec<String> {
    if spec
        .area
        .height
        .saturating_sub(search_height + notice_height)
        < 6
    {
        return Vec::new();
    }
    spec.selection
        .selected_index()
        .and_then(|choice_index| {
            if let Some(choice) = spec.choices.get(choice_index) {
                let configured = if choice.configured {
                    format!("  {}", tr(strings::CONFIGURED))
                } else {
                    String::new()
                };
                Some(format!("{}  {}{configured}", choice.id, choice.method))
            } else if !spec.flow.logout && choice_index == spec.choices.len() {
                Some(add_custom_provider_row())
            } else {
                None
            }
        })
        .map_or_default(|text| {
            wrap_line(&text, spec.area.width.max(1) as usize)
                .into_iter()
                .take(2)
                .collect()
        })
}

fn draw_provider_list(
    frame: &mut Frame<'_>,
    list_area: Rect,
    spec: &ProviderSelectSpec<'_>,
    hit_map: &mut HitMap,
) {
    let (inner, _) = render_section_box(
        frame,
        list_area,
        &PanelSpec {
            title: Some(&tr(strings::PROVIDERS_TITLE)),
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
        render_text_lines(
            frame,
            inner,
            &tr(strings::EMPTY_FILTERED),
            spec.theme.text_muted,
        );
        hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
        return;
    }
    let width = inner.width as usize;
    let mut lines = Vec::new();
    let mut hits = Vec::new();
    for (position, (choice_index, _)) in spec.selection.visible().iter().enumerate() {
        lines.push(provider_line(
            *choice_index,
            spec.choices,
            spec.flow.logout,
            position == spec.selection.selected_position(),
            width,
            spec.theme,
        ));
        hits.push(ViewportHit {
            line: position,
            start_col: 0,
            end_col: width,
            target: HitTarget::LoginRow(position),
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
        spec.theme,
    );
}

fn provider_line(
    choice_index: usize,
    choices: &[ProviderChoice],
    logout: bool,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let gutter = if focused {
        glyphs::FOCUS_GUTTER
    } else {
        glyphs::EMPTY_GUTTER
    };
    let mut spans = Vec::new();
    spans.push(Span::styled(
        gutter,
        if focused {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        },
    ));
    if let Some(choice) = choices.get(choice_index) {
        let configured = if choice.configured {
            format!(" {} ", tr(strings::CONFIGURED))
        } else {
            String::new()
        };
        let fixed =
            display_width(gutter) + display_width(&choice.method) + display_width(&configured) + 3;
        spans.push(Span::styled(
            truncate_ellipsis(&choice.id, width.saturating_sub(fixed).max(1)),
            Style::default()
                .fg(if focused {
                    theme.text_strong
                } else {
                    theme.accent
                })
                .add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::raw(" "));
        spans.push(Span::styled(
            choice.method.clone(),
            Style::default().fg(theme.text_muted),
        ));
        if choice.configured {
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                configured,
                Style::default().fg(theme.success).bg(theme.surface),
            ));
        }
    } else if !logout && choice_index == choices.len() {
        spans.push(Span::styled(
            truncate_ellipsis(&add_custom_provider_row(), width.saturating_sub(2).max(1)),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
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
