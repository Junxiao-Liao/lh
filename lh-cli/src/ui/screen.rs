use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph},
};
use unicode_width::UnicodeWidthChar;

use super::{
    callout::{Callout, render_callout},
    glyphs::{CRUMB_SEP, ELLIPSIS, HAIRLINE},
    scrollbar::{ScrollbarMetrics, ScrollbarState, render_scrollbar},
};
use crate::{theme::Theme, transcript::display_width};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinnedDockMetrics {
    pub body_area: Rect,
    pub pinned_area: Rect,
    pub scrollbar: Option<ScrollbarMetrics>,
    pub title_row_y: u16,
    pub bottom_row_y: u16,
}

pub fn render_screen(frame: &mut Frame, area: Rect, screen: ScreenFrame<'_>, theme: &Theme) {
    render_screen_with_metrics(frame, area, screen, theme);
}

pub fn render_screen_with_metrics(
    frame: &mut Frame,
    area: Rect,
    screen: ScreenFrame<'_>,
    theme: &Theme,
) -> ScreenRenderMetrics {
    render_screen_with_metrics_drag(frame, area, screen, theme, false)
}

pub fn render_screen_with_metrics_drag(
    frame: &mut Frame,
    area: Rect,
    screen: ScreenFrame<'_>,
    theme: &Theme,
    dragging_scrollbar: bool,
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
    render_hairline_row(frame, Rect::new(area.x, area.y + 1, area.width, 1), theme);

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
    render_hairline_row(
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
    let scrollbar = render_middle_with_callout(
        frame,
        middle_area,
        &screen.body,
        screen.callout.as_ref(),
        screen.scroll,
        theme,
        dragging_scrollbar,
    );
    ScreenRenderMetrics {
        body_area: middle_area,
        scrollbar,
        title_row_y: area.y,
        bottom_row_y: bottom_y,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_dock(
    frame: &mut Frame,
    area: Rect,
    title_left: Vec<Span<'static>>,
    title_right: Vec<Span<'static>>,
    body: Vec<Line<'static>>,
    callout: Option<Callout<'_>>,
    bottom_line: Line<'static>,
    scroll: usize,
    theme: &Theme,
) {
    render_dock_with_metrics(
        frame,
        area,
        title_left,
        title_right,
        body,
        callout,
        bottom_line,
        scroll,
        theme,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn render_dock_with_pinned(
    frame: &mut Frame,
    area: Rect,
    title_left: Vec<Span<'static>>,
    title_right: Vec<Span<'static>>,
    body: Vec<Line<'static>>,
    pinned_footer: Vec<Line<'static>>,
    bottom_line: Line<'static>,
    scroll: usize,
    theme: &Theme,
    dragging_scrollbar: bool,
) -> PinnedDockMetrics {
    if area.width == 0 || area.height == 0 {
        return PinnedDockMetrics {
            body_area: Rect::new(area.x, area.y, 0, 0),
            pinned_area: Rect::new(area.x, area.y, 0, 0),
            scrollbar: None,
            title_row_y: area.y,
            bottom_row_y: area.y,
        };
    }
    clear_surface(frame, area, theme);
    render_hairline_row(frame, Rect::new(area.x, area.y, area.width, 1), theme);
    let title_row_y = area.y + 1;
    let bottom_row_y = area.y + area.height - 1;
    if area.height >= 2 {
        let title_line = compose_title_row(title_left, title_right, area.width as usize);
        frame.render_widget(
            Paragraph::new(title_line),
            Rect::new(area.x, title_row_y, area.width, 1),
        );
    }
    if area.height >= 2 {
        render_hairline_row(frame, Rect::new(area.x, bottom_row_y, area.width, 1), theme);
    }
    if area.height >= 3 {
        frame.render_widget(
            Paragraph::new(bottom_line),
            Rect::new(area.x, bottom_row_y.saturating_sub(1), area.width, 1),
        );
    }
    let middle_y = area.y + 2;
    let middle_height = area.height.saturating_sub(4);
    if middle_height == 0 {
        return PinnedDockMetrics {
            body_area: Rect::new(area.x, middle_y, area.width, 0),
            pinned_area: Rect::new(area.x, middle_y, area.width, 0),
            scrollbar: None,
            title_row_y,
            bottom_row_y: bottom_row_y.saturating_sub(1),
        };
    }
    let pinned_height = (pinned_footer.len() as u16).min(middle_height);
    let body_height = middle_height.saturating_sub(pinned_height);
    let body_area = Rect::new(area.x, middle_y, area.width, body_height);
    let pinned_area = Rect::new(
        area.x,
        middle_y.saturating_add(body_height),
        area.width,
        pinned_height,
    );
    let needs_scrollbar = body_height > 0 && body.len() > body_height as usize;
    let body_width = if needs_scrollbar {
        area.width.saturating_sub(1)
    } else {
        area.width
    };
    if body_height > 0 && !body.is_empty() {
        let max_scroll = body.len().saturating_sub(body_height as usize);
        let clamped = scroll.min(max_scroll);
        let end = (clamped + body_height as usize).min(body.len());
        frame.render_widget(
            Paragraph::new(body[clamped..end].to_vec()),
            Rect::new(area.x, middle_y, body_width, body_height),
        );
    }
    if pinned_height > 0 {
        frame.render_widget(Paragraph::new(pinned_footer), pinned_area);
    }
    let scrollbar = if needs_scrollbar {
        render_scrollbar(
            frame,
            body_area,
            ScrollbarState {
                total_items: body.len(),
                viewport_items: body_height as usize,
                offset: scroll,
            },
            theme,
            dragging_scrollbar,
        )
    } else {
        None
    };
    PinnedDockMetrics {
        body_area,
        pinned_area,
        scrollbar,
        title_row_y,
        bottom_row_y: bottom_row_y.saturating_sub(1),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_dock_with_metrics(
    frame: &mut Frame,
    area: Rect,
    title_left: Vec<Span<'static>>,
    title_right: Vec<Span<'static>>,
    body: Vec<Line<'static>>,
    callout: Option<Callout<'_>>,
    bottom_line: Line<'static>,
    scroll: usize,
    theme: &Theme,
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
    render_hairline_row(frame, Rect::new(area.x, area.y, area.width, 1), theme);

    let bottom_row_y = area.y + area.height - 1;
    if area.height == 1 {
        return ScreenRenderMetrics {
            body_area: Rect::new(area.x, area.y + 1, area.width, 0),
            scrollbar: None,
            title_row_y: area.y,
            bottom_row_y,
        };
    }
    let title_line = compose_title_row(title_left, title_right, area.width as usize);
    frame.render_widget(
        Paragraph::new(title_line),
        Rect::new(area.x, area.y + 1, area.width, 1),
    );

    if area.height == 2 {
        return ScreenRenderMetrics {
            body_area: Rect::new(area.x, area.y + 2, area.width, 0),
            scrollbar: None,
            title_row_y: area.y + 1,
            bottom_row_y,
        };
    }
    if area.height == 3 {
        render_hairline_row(frame, Rect::new(area.x, area.y + 2, area.width, 1), theme);
        return ScreenRenderMetrics {
            body_area: Rect::new(area.x, area.y + 2, area.width, 0),
            scrollbar: None,
            title_row_y: area.y + 1,
            bottom_row_y,
        };
    }

    let bottom_rule_y = area.y + area.height - 1;
    let action_y = bottom_rule_y - 1;
    frame.render_widget(
        Paragraph::new(bottom_line),
        Rect::new(area.x, action_y, area.width, 1),
    );
    render_hairline_row(
        frame,
        Rect::new(area.x, bottom_rule_y, area.width, 1),
        theme,
    );

    let middle_area = Rect::new(area.x, area.y + 2, area.width, area.height - 4);
    let scrollbar = render_middle_with_callout(
        frame,
        middle_area,
        &body,
        callout.as_ref(),
        scroll,
        theme,
        false,
    );
    ScreenRenderMetrics {
        body_area: middle_area,
        scrollbar,
        title_row_y: area.y + 1,
        bottom_row_y: action_y,
    }
}

pub fn truncate_ellipsis(text: &str, max_width: usize) -> String {
    if max_width == 0 {
        return String::new();
    }
    if display_width(text) <= max_width {
        return text.to_owned();
    }
    if max_width == 1 {
        return ELLIPSIS.to_owned();
    }
    let mut out = String::new();
    let mut used = 0usize;
    let limit = max_width - display_width(ELLIPSIS);
    for ch in text.chars() {
        let cw = if ch == '\t' {
            4
        } else {
            ch.width().unwrap_or(0)
        };
        if used + cw > limit {
            break;
        }
        out.push(ch);
        used += cw;
    }
    out.push_str(ELLIPSIS);
    out
}

fn clear_surface(frame: &mut Frame, area: Rect, theme: &Theme) {
    frame.render_widget(Clear, area);
    if theme.surface != Color::Reset {
        frame.render_widget(
            Block::default().style(Style::default().bg(theme.surface)),
            area,
        );
    }
}

fn render_hairline_row(frame: &mut Frame, area: Rect, theme: &Theme) {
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
        &breadcrumbs[1..]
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

fn compose_title_row(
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

fn truncate_spans_ellipsis(spans: Vec<Span<'static>>, max_width: usize) -> Vec<Span<'static>> {
    let total: usize = spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();
    if total <= max_width {
        return spans;
    }
    if max_width == 0 {
        return Vec::new();
    }
    if max_width == 1 {
        return vec![Span::raw(ELLIPSIS)];
    }
    let limit = max_width - display_width(ELLIPSIS);
    let mut output = Vec::new();
    let mut used = 0usize;
    let mut last_style = Style::default();
    for span in spans {
        let mut text = String::new();
        let mut clipped = false;
        for character in span.content.chars() {
            let character_width = if character == '\t' {
                4
            } else {
                character.width().unwrap_or(0)
            };
            if used + character_width > limit {
                clipped = true;
                break;
            }
            text.push(character);
            used += character_width;
        }
        if !text.is_empty() {
            last_style = span.style;
            output.push(Span::styled(text, span.style));
        }
        if clipped || used >= limit {
            break;
        }
    }
    output.push(Span::styled(ELLIPSIS, last_style));
    output
}

fn render_middle_with_callout(
    frame: &mut Frame,
    area: Rect,
    body: &[Line<'static>],
    callout: Option<&Callout<'_>>,
    scroll: usize,
    theme: &Theme,
    dragging_scrollbar: bool,
) -> Option<ScrollbarMetrics> {
    if area.height == 0 || area.width == 0 {
        return None;
    }
    let middle_height = area.height as usize;
    let callout_lines = callout
        .map(|c| render_callout(c, area.width as usize, theme))
        .unwrap_or_default();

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
    let body_width = if needs_scrollbar {
        area.width.saturating_sub(1)
    } else {
        area.width
    };
    if body_height > 0 && !body.is_empty() {
        let max_scroll = body.len().saturating_sub(body_height);
        let clamped_scroll = scroll.min(max_scroll);
        let end = (clamped_scroll + body_height).min(body.len());
        let visible_body = body[clamped_scroll..end].to_vec();
        frame.render_widget(
            Paragraph::new(visible_body),
            Rect::new(area.x, area.y, body_width, body_height as u16),
        );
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
            frame.render_widget(
                Paragraph::new(shown),
                Rect::new(area.x, area.y + offset as u16, area.width, count),
            );
        }
    }
    scrollbar
}
