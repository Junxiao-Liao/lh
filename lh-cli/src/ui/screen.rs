use lh_core::api::config::WriteScope;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph},
};

use crate::theme::Theme;

use super::{
    Callout, KeyHint, OverlayInputMetrics, ScrollbarMetrics, ScrollbarState,
    glyphs::{CRUMB_SEP, HAIRLINE},
    hit_map::HitMap,
    panel::register_box_line_regions,
    register_action_bar_keys, register_scope_chips, render_action_bar_with_hits, render_callout,
    render_scope_chips, render_scrollbar,
    text::{display_width, truncate_spans_ellipsis},
};

pub struct ScreenFrame<'a> {
    pub breadcrumbs: &'a [&'a str],
    pub right_chips: Vec<Span<'static>>,
    pub body: Vec<Line<'static>>,
    pub callout: Option<Callout<'a>>,
    pub bottom_line: Line<'static>,
    pub scroll: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenRenderMetrics {
    pub body_area: Rect,
    pub scrollbar: Option<ScrollbarMetrics>,
    pub title_row_y: u16,
    pub bottom_row_y: u16,
}

#[derive(Clone, Copy)]
pub struct ScreenWithInput {
    pub input: Option<OverlayInputMetrics>,
    pub screen: ScreenRenderMetrics,
}

pub fn draw_empty_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    breadcrumbs: &[&str],
    key_hints: &[(&'static str, String)],
    theme: &Theme,
    hit_map: &mut HitMap,
) -> ScreenRenderMetrics {
    draw_empty_screen_with_chips(
        frame,
        area,
        (breadcrumbs, Vec::new()),
        key_hints,
        theme,
        hit_map,
    )
}

pub fn draw_empty_screen_with_chips(
    frame: &mut Frame<'_>,
    area: Rect,
    (breadcrumbs, right_chips): (&[&str], Vec<Span<'static>>),
    key_hints: &[(&'static str, String)],
    theme: &Theme,
    hit_map: &mut HitMap,
) -> ScreenRenderMetrics {
    let hints: Vec<KeyHint<'_>> = key_hints
        .iter()
        .map(|(key, label)| KeyHint { key, label })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, area.width as usize, theme);
    let metrics = render_screen_with_metrics_hits(
        frame,
        area,
        ScreenFrame {
            breadcrumbs,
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
    metrics
}

pub fn draw_empty_screen_with_scope(
    frame: &mut Frame<'_>,
    area: Rect,
    (breadcrumbs, scope): (&[&str], WriteScope),
    key_hints: &[(&'static str, String)],
    theme: &Theme,
    hit_map: &mut HitMap,
) -> ScreenRenderMetrics {
    let chips = render_scope_chips(scope, theme);
    let screen = draw_empty_screen_with_chips(
        frame,
        area,
        (breadcrumbs, chips.spans.clone()),
        key_hints,
        theme,
        hit_map,
    );
    let title = build_breadcrumb_spans(breadcrumbs, theme);
    if let Some(start) = title_row_right_start(&title, &chips.spans, area.width as usize) {
        let x = area.x.saturating_add(start as u16);
        register_scope_chips(&chips, x, screen.title_row_y, hit_map);
    }
    screen
}

pub fn render_screen(frame: &mut Frame<'_>, area: Rect, screen: ScreenFrame<'_>, theme: &Theme) {
    render_screen_with_metrics(frame, area, screen, theme);
}

pub fn render_screen_with_metrics(
    frame: &mut Frame<'_>,
    area: Rect,
    screen: ScreenFrame<'_>,
    theme: &Theme,
) -> ScreenRenderMetrics {
    render_screen_inner(frame, area, screen, theme, false, None)
}

pub fn render_screen_with_metrics_hits(
    frame: &mut Frame<'_>,
    area: Rect,
    screen: ScreenFrame<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> ScreenRenderMetrics {
    render_screen_inner(frame, area, screen, theme, false, Some(hit_map))
}

pub fn render_screen_with_metrics_drag(
    frame: &mut Frame<'_>,
    area: Rect,
    screen: ScreenFrame<'_>,
    theme: &Theme,
    dragging_scrollbar: bool,
) -> ScreenRenderMetrics {
    render_screen_inner(frame, area, screen, theme, dragging_scrollbar, None)
}

pub fn render_screen_with_metrics_drag_hits(
    frame: &mut Frame<'_>,
    area: Rect,
    screen: ScreenFrame<'_>,
    theme: &Theme,
    dragging_scrollbar: bool,
    hit_map: &mut HitMap,
) -> ScreenRenderMetrics {
    render_screen_inner(
        frame,
        area,
        screen,
        theme,
        dragging_scrollbar,
        Some(hit_map),
    )
}

fn render_screen_inner(
    frame: &mut Frame<'_>,
    area: Rect,
    screen: ScreenFrame<'_>,
    theme: &Theme,
    dragging_scrollbar: bool,
    mut hit_map: Option<&mut HitMap>,
) -> ScreenRenderMetrics {
    if area.width == 0 || area.height == 0 {
        return ScreenRenderMetrics {
            body_area: Rect::new(area.x, area.y, 0, 0),
            scrollbar: None,
            title_row_y: area.y,
            bottom_row_y: area.y,
        };
    }
    clear_surface(frame, area, theme);
    if let Some(hit_map) = hit_map.as_deref_mut() {
        hit_map.push_selection_region(Rect::new(area.x, area.y, area.width, 1));
        if area.height > 0 {
            hit_map.push_selection_region(Rect::new(
                area.x,
                area.y + area.height - 1,
                area.width,
                1,
            ));
        }
    }

    let title_spans = build_breadcrumb_spans(screen.breadcrumbs, theme);
    let title_line = compose_title_row(title_spans, screen.right_chips, area.width as usize);
    frame.render_widget(
        Paragraph::new(title_line),
        Rect::new(area.x, area.y, area.width, 1),
    );

    let bottom_row_y = area.y + area.height - 1;
    if area.height == 1 {
        return ScreenRenderMetrics {
            body_area: Rect::new(area.x, area.y + 1, area.width, 0),
            scrollbar: None,
            title_row_y: area.y,
            bottom_row_y,
        };
    }
    render_hairline(frame, Rect::new(area.x, area.y + 1, area.width, 1), theme);

    if area.height == 2 {
        return ScreenRenderMetrics {
            body_area: Rect::new(area.x, area.y + 2, area.width, 0),
            scrollbar: None,
            title_row_y: area.y,
            bottom_row_y,
        };
    }
    if area.height == 3 {
        frame.render_widget(
            Paragraph::new(screen.bottom_line),
            Rect::new(area.x, area.y + 2, area.width, 1),
        );
        return ScreenRenderMetrics {
            body_area: Rect::new(area.x, area.y + 2, area.width, 0),
            scrollbar: None,
            title_row_y: area.y,
            bottom_row_y: area.y + 2,
        };
    }

    let bottom_y = area.y + area.height - 1;
    let bottom_rule_y = bottom_y - 1;
    render_hairline(
        frame,
        Rect::new(area.x, bottom_rule_y, area.width, 1),
        theme,
    );
    frame.render_widget(
        Paragraph::new(screen.bottom_line),
        Rect::new(area.x, bottom_y, area.width, 1),
    );

    let breathing = u16::from(area.height >= 18);
    let middle_area = Rect::new(
        area.x,
        area.y + 2 + breathing,
        area.width,
        area.height.saturating_sub(4 + breathing),
    );
    if let Some(hit_map) = hit_map.as_deref_mut() {
        hit_map.push_selection_region(middle_area);
    }
    let scrollbar = render_middle_with_callout(
        frame,
        middle_area,
        MiddleAreaSpec {
            body: &screen.body,
            callout: screen.callout.as_ref(),
            scroll: screen.scroll,
            dragging_scrollbar,
        },
        theme,
        hit_map,
    );
    ScreenRenderMetrics {
        body_area: middle_area,
        scrollbar,
        title_row_y: area.y,
        bottom_row_y: bottom_y,
    }
}

pub(super) fn clear_surface(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    frame.render_widget(Clear, area);
    if theme.surface != Color::Reset {
        frame.render_widget(
            Block::default().style(Style::default().bg(theme.surface)),
            area,
        );
    }
}

pub fn render_hairline(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    let line = Line::from(Span::styled(
        HAIRLINE.repeat(area.width as usize),
        Style::default().fg(theme.border),
    ));
    frame.render_widget(Paragraph::new(line), area);
}

pub fn build_breadcrumb_spans(breadcrumbs: &[&str], theme: &Theme) -> Vec<Span<'static>> {
    let faint = Style::default().fg(theme.text_faint);
    let strong = Style::default()
        .fg(theme.text_strong)
        .add_modifier(Modifier::BOLD);

    let crumbs = if breadcrumbs.first().copied() == Some("lh") {
        breadcrumbs.get(1..).unwrap_or(&[])
    } else {
        breadcrumbs
    };

    if crumbs.is_empty() {
        return vec![Span::styled("lh", strong)];
    }

    let mut spans = vec![Span::styled("lh", faint)];
    let last_index = crumbs.len() - 1;
    for (index, crumb) in crumbs.iter().enumerate() {
        spans.push(Span::styled(CRUMB_SEP, faint));
        let style = if index == last_index { strong } else { faint };
        spans.push(Span::styled((*crumb).to_owned(), style));
    }
    spans
}

pub fn title_row_right_start(
    left_spans: &[Span<'static>],
    right_spans: &[Span<'static>],
    width: usize,
) -> Option<usize> {
    if width == 0 || right_spans.is_empty() {
        return None;
    }
    let left_width = 1 + left_spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum::<usize>();
    let right_width = right_spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum::<usize>();
    let right_limit = width.saturating_sub(1);
    let fits = left_width + 2 + right_width <= right_limit || right_width + 6 <= right_limit;
    fits.then_some(right_limit.saturating_sub(right_width))
}

pub(super) fn compose_title_row(
    left_spans: Vec<Span<'static>>,
    right_spans: Vec<Span<'static>>,
    width: usize,
) -> Line<'static> {
    let right_start = title_row_right_start(&left_spans, &right_spans, width);
    let mut spans = vec![Span::raw(" ")];
    spans.extend(left_spans);
    let mut left_width: usize = spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();

    let right_width: usize = right_spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();
    let right_limit = width.saturating_sub(1);
    if right_width == 0 || right_start.is_none() {
        return Line::from(spans);
    }
    if left_width + 2 + right_width <= right_limit {
        let gap = right_limit - left_width - right_width;
        spans.push(Span::raw(" ".repeat(gap)));
        spans.extend(right_spans);
        return Line::from(spans);
    }
    if right_width + 6 <= right_limit {
        let left_budget = right_limit - right_width - 2;
        spans = truncate_spans_ellipsis(spans, left_budget);
        left_width = spans
            .iter()
            .map(|span| display_width(span.content.as_ref()))
            .sum();
        let gap = right_limit.saturating_sub(left_width + right_width);
        spans.push(Span::raw(" ".repeat(gap)));
        spans.extend(right_spans);
    }
    Line::from(spans)
}

#[derive(Clone, Copy)]
pub(super) struct MiddleAreaSpec<'a> {
    pub(super) body: &'a [Line<'static>],
    pub(super) callout: Option<&'a Callout<'a>>,
    pub(super) scroll: usize,
    pub(super) dragging_scrollbar: bool,
}

pub(super) fn render_middle_with_callout(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: MiddleAreaSpec<'_>,
    theme: &Theme,
    mut hit_map: Option<&mut HitMap>,
) -> Option<ScrollbarMetrics> {
    let MiddleAreaSpec {
        body,
        callout,
        scroll,
        dragging_scrollbar,
    } = spec;
    if area.height == 0 || area.width == 0 {
        return None;
    }
    let middle_height = area.height as usize;
    let callout_lines = callout.map_or_default(|c| render_callout(c, area.width as usize, theme));

    let (body_height, callout_start_offset) = if callout_lines.is_empty() {
        (middle_height, None)
    } else if middle_height >= callout_lines.len() + 2 {
        let body_h = middle_height - callout_lines.len() - 1;
        (body_h, Some(body_h + 1))
    } else {
        let shown_callout = callout_lines.len().min(middle_height);
        let body_h = middle_height.saturating_sub(shown_callout);
        (body_h, Some(body_h))
    };

    let needs_scrollbar = body_height > 0 && body.len() > body_height;
    let body_width = area.width.saturating_sub(1).max(1);
    if let Some(hit_map) = hit_map.as_deref_mut() {
        hit_map.push_selection_region(Rect::new(area.x, area.y, body_width, area.height));
    }
    if body_height > 0 && !body.is_empty() {
        let max_scroll = body.len().saturating_sub(body_height);
        let clamped_scroll = scroll.min(max_scroll);
        let end = (clamped_scroll + body_height).min(body.len());
        if let Some(hit_map) = hit_map.as_deref_mut() {
            register_box_line_regions(
                hit_map,
                body,
                Rect::new(area.x, area.y, body_width, body_height as u16),
                clamped_scroll,
            );
        }
        if let Some(visible_body) = body.get(clamped_scroll..end) {
            frame.render_widget(
                Paragraph::new(visible_body.to_vec()),
                Rect::new(area.x, area.y, body_width, body_height as u16),
            );
        }
    }
    let scrollbar = if needs_scrollbar {
        render_scrollbar(
            frame,
            Rect::new(area.x, area.y, area.width, body_height as u16),
            ScrollbarState {
                total_items: body.len(),
                viewport_items: body_height,
                offset: scroll,
            },
            theme,
            dragging_scrollbar,
        )
    } else {
        None
    };

    if let Some(offset) = callout_start_offset {
        let available = middle_height.saturating_sub(offset);
        if available > 0 && !callout_lines.is_empty() {
            let shown = callout_lines
                .into_iter()
                .take(available)
                .collect::<Vec<_>>();
            let count = shown.len() as u16;
            if let Some(hit_map) = hit_map {
                hit_map.push_selection_region(Rect::new(
                    area.x,
                    area.y + offset as u16,
                    area.width,
                    count,
                ));
            }
            frame.render_widget(
                Paragraph::new(shown),
                Rect::new(area.x, area.y + offset as u16, area.width, count),
            );
        }
    }
    scrollbar
}
