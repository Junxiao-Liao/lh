use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType},
};
use unicode_width::UnicodeWidthChar;

use super::{
    glyphs::{
        BOX_BOTTOM_LEFT, BOX_BOTTOM_RIGHT, BOX_TOP_LEFT, BOX_TOP_RIGHT, BOX_VERTICAL, HAIRLINE,
    },
    screen::truncate_ellipsis,
};
use crate::{theme::Theme, transcript::display_width};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelTone {
    Default,
    Accent,
    Success,
    Warning,
    Error,
}

pub struct PanelSpec<'a> {
    pub title: Option<&'a str>,
    pub badge: Option<&'a str>,
    pub focused: bool,
    pub tone: PanelTone,
    pub fill_bg: Option<Color>,
}

pub fn render_panel(
    frame: &mut Frame,
    area: Rect,
    spec: &PanelSpec<'_>,
    theme: &Theme,
) -> Rect {
    let border_color = if spec.focused {
        theme.border_focus
    } else {
        tone_color(spec.tone, theme).unwrap_or(theme.border)
    };
    let border_style = if spec.focused {
        Style::default()
            .fg(border_color)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(border_color)
    };
    let mut block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(border_style);
    if let Some(fill) = spec.fill_bg {
        block = block.style(Style::default().bg(fill));
    }
    if let Some(title) = spec.title.filter(|title| !title.is_empty()) {
        let color = tone_color(spec.tone, theme).unwrap_or(theme.title);
        block = block.title(Line::from(Span::styled(
            title.to_owned(),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )));
    }
    if let Some(badge) = spec.badge.filter(|badge| !badge.is_empty()) {
        block = block.title(
            Line::from(Span::styled(
                badge.to_owned(),
                Style::default().fg(theme.accent_secondary),
            ))
            .right_aligned(),
        );
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);
    inner
}

pub fn render_section_box(
    frame: &mut Frame,
    area: Rect,
    spec: &PanelSpec<'_>,
    reserve_scrollbar: bool,
    theme: &Theme,
) -> (Rect, Option<Rect>) {
    let inner = render_panel(frame, area, spec, theme);
    if reserve_scrollbar && inner.width > 0 {
        let content = Rect::new(inner.x, inner.y, inner.width.saturating_sub(1), inner.height);
        let scrollbar = Rect::new(inner.x + inner.width - 1, inner.y, 1, inner.height);
        (content, Some(scrollbar))
    } else {
        (inner, None)
    }
}

pub fn box_lines(
    title: Option<&str>,
    badge: Option<&str>,
    lines: Vec<Line<'static>>,
    width: usize,
    focused: bool,
    tone: PanelTone,
    theme: &Theme,
) -> Vec<Line<'static>> {
    if width == 0 {
        return Vec::new();
    }
    let border_color = if focused {
        theme.border_focus
    } else {
        tone_color(tone, theme).unwrap_or(theme.border)
    };
    let border_style = Style::default().fg(border_color);
    if width < 4 {
        let mut output = vec![Line::from(Span::styled(
            narrow_horizontal(width, BOX_TOP_LEFT, BOX_TOP_RIGHT),
            border_style,
        ))];
        for _ in &lines {
            output.push(Line::from(Span::styled(narrow_vertical(width), border_style)));
        }
        output.push(Line::from(Span::styled(
            narrow_horizontal(width, BOX_BOTTOM_LEFT, BOX_BOTTOM_RIGHT),
            border_style,
        )));
        return output;
    }

    let inner_width = width - 2;
    let title_color = tone_color(tone, theme).unwrap_or(theme.title);
    let title_text = title
        .filter(|title| !title.is_empty())
        .map(|title| format!(" {title} "));
    let badge_text = badge
        .filter(|badge| !badge.is_empty())
        .map(|badge| format!(" {badge} "));
    let (title_text, badge_text) = fit_top_labels(title_text, badge_text, inner_width);
    let title_width = title_text.as_deref().map(display_width).unwrap_or(0);
    let badge_width = badge_text.as_deref().map(display_width).unwrap_or(0);
    let title_edge = usize::from(title_width > 0);
    let badge_edge = usize::from(badge_width > 0);
    let filler_width = inner_width.saturating_sub(title_width + badge_width + title_edge + badge_edge);

    let mut top_spans = vec![Span::styled(BOX_TOP_LEFT, border_style)];
    if title_width > 0 {
        top_spans.push(Span::styled(HAIRLINE, border_style));
        top_spans.push(Span::styled(
            title_text.unwrap_or_default(),
            Style::default()
                .fg(title_color)
                .add_modifier(Modifier::BOLD),
        ));
    }
    top_spans.push(Span::styled(HAIRLINE.repeat(filler_width), border_style));
    if badge_width > 0 {
        top_spans.push(Span::styled(
            badge_text.unwrap_or_default(),
            Style::default().fg(theme.accent_secondary),
        ));
        top_spans.push(Span::styled(HAIRLINE, border_style));
    }
    top_spans.push(Span::styled(BOX_TOP_RIGHT, border_style));

    let content_width = width - 4;
    let mut output = vec![exact_line(top_spans, width, border_style)];
    for line in lines {
        let clipped = clip_line(&line, content_width);
        let used: usize = clipped
            .iter()
            .map(|span| display_width(span.content.as_ref()))
            .sum();
        let mut spans = vec![
            Span::styled(BOX_VERTICAL, border_style),
            Span::raw(" "),
        ];
        spans.extend(clipped);
        spans.push(Span::raw(" ".repeat(content_width.saturating_sub(used) + 1)));
        spans.push(Span::styled(BOX_VERTICAL, border_style));
        output.push(Line::from(spans));
    }
    output.push(Line::from(vec![
        Span::styled(BOX_BOTTOM_LEFT, border_style),
        Span::styled(HAIRLINE.repeat(width.saturating_sub(2)), border_style),
        Span::styled(BOX_BOTTOM_RIGHT, border_style),
    ]));
    output
}

fn narrow_horizontal(width: usize, left: &str, right: &str) -> String {
    if width == 1 {
        left.to_owned()
    } else {
        format!("{left}{}{right}", HAIRLINE.repeat(width.saturating_sub(2)))
    }
}

fn narrow_vertical(width: usize) -> String {
    match width {
        1 => BOX_VERTICAL.to_owned(),
        2 => format!("{BOX_VERTICAL}{BOX_VERTICAL}"),
        _ => format!("{BOX_VERTICAL} {BOX_VERTICAL}"),
    }
}

fn tone_color(tone: PanelTone, theme: &Theme) -> Option<Color> {
    match tone {
        PanelTone::Default => None,
        PanelTone::Accent => Some(theme.accent),
        PanelTone::Success => Some(theme.success),
        PanelTone::Warning => Some(theme.warning),
        PanelTone::Error => Some(theme.error),
    }
}

fn fit_top_labels(
    title: Option<String>,
    badge: Option<String>,
    width: usize,
) -> (Option<String>, Option<String>) {
    let Some(mut title) = title else {
        let badge = badge.map(|badge| truncate_ellipsis(&badge, width.saturating_sub(1)));
        return (None, badge);
    };
    let Some(mut badge) = badge else {
        return (
            Some(truncate_ellipsis(&title, width.saturating_sub(1))),
            None,
        );
    };
    let available = width.saturating_sub(2);
    if display_width(&title) + display_width(&badge) > available {
        let badge_budget = available / 3;
        badge = truncate_ellipsis(&badge, badge_budget);
        let title_budget = available.saturating_sub(display_width(&badge));
        title = truncate_ellipsis(&title, title_budget);
    }
    if display_width(&title) + display_width(&badge) > available {
        let badge_budget = available.saturating_sub(display_width(&title));
        badge = truncate_ellipsis(&badge, badge_budget);
    }
    (Some(title), Some(badge))
}

fn exact_line(
    spans: Vec<Span<'static>>,
    width: usize,
    padding_style: Style,
) -> Line<'static> {
    let used: usize = spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();
    let mut spans = clip_spans(spans, width);
    if used < width {
        spans.push(Span::styled(" ".repeat(width - used), padding_style));
    }
    Line::from(spans)
}

pub(crate) fn clip_line(line: &Line<'static>, width: usize) -> Vec<Span<'static>> {
    clip_spans(line.spans.clone(), width)
}

fn clip_spans(spans: Vec<Span<'static>>, width: usize) -> Vec<Span<'static>> {
    let mut output = Vec::new();
    let mut remaining = width;
    for span in spans {
        if remaining == 0 {
            break;
        }
        let mut text = String::new();
        let mut used = 0usize;
        let mut clipped = false;
        for character in span.content.chars() {
            let character_width = if character == '\t' {
                4
            } else {
                character.width().unwrap_or(0)
            };
            if used + character_width > remaining {
                clipped = true;
                break;
            }
            text.push(character);
            used += character_width;
        }
        if !text.is_empty() {
            output.push(Span::styled(text, span.style));
        }
        remaining = remaining.saturating_sub(used);
        if clipped {
            break;
        }
    }
    output
}
