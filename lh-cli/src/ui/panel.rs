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
        BOX_BOTTOM_LEFT, BOX_BOTTOM_RIGHT, BOX_HORIZONTAL, BOX_TOP_LEFT, BOX_TOP_RIGHT,
        BOX_VERTICAL, THICK_BOTTOM_LEFT, THICK_BOTTOM_RIGHT, THICK_HORIZONTAL, THICK_TOP_LEFT,
        THICK_TOP_RIGHT, THICK_VERTICAL,
    },
    text::{spans_display_width, truncate_ellipsis, wrap_spans},
};
use crate::{theme::Theme, transcript::display_width};

use super::hit_map::HitMap;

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
    frame: &mut Frame<'_>,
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
    let border_type = if spec.focused {
        BorderType::Thick
    } else {
        BorderType::Rounded
    };
    let mut block = Block::bordered()
        .border_type(border_type)
        .border_style(border_style);
    if let Some(fill) = spec.fill_bg {
        block = block.style(Style::default().bg(fill));
    }
    if let Some(title) = spec.title.filter(|title| !title.is_empty()) {
        let color = if spec.focused {
            tone_color(spec.tone, theme).unwrap_or(theme.title)
        } else {
            tone_color(spec.tone, theme).unwrap_or(theme.text_muted)
        };
        block = block.title(Line::from(Span::styled(
            title.to_owned(),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )));
    }
    let default_active_badge = super::tr(super::strings::ACTIVE_BADGE);
    let active_badge = if spec.focused && spec.badge.is_none() {
        Some(default_active_badge.as_str())
    } else {
        spec.badge
    };
    if let Some(badge) = active_badge.filter(|badge| !badge.is_empty()) {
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
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &PanelSpec<'_>,
    reserve_scrollbar: bool,
    theme: &Theme,
) -> (Rect, Option<Rect>) {
    let inner = render_panel(frame, area, spec, theme);
    if reserve_scrollbar && inner.width > 0 {
        let content = Rect::new(
            inner.x,
            inner.y,
            inner.width.saturating_sub(1),
            inner.height,
        );
        let scrollbar = Rect::new(inner.x + inner.width - 1, inner.y, 1, inner.height);
        (content, Some(scrollbar))
    } else {
        (inner, None)
    }
}

pub fn register_box_line_regions(
    hit_map: &mut HitMap,
    lines: &[Line<'static>],
    viewport: Rect,
    offset: usize,
) {
    if viewport.width < 4 || viewport.height == 0 {
        return;
    }
    let mut index = 0usize;
    while let Some(line) = lines.get(index) {
        let Some(width) = box_top_width(line) else {
            index += 1;
            continue;
        };
        let mut bottom = index + 1;
        while lines
            .get(bottom)
            .is_some_and(|candidate| is_box_middle(candidate, width))
        {
            bottom += 1;
        }
        if lines
            .get(bottom)
            .is_some_and(|candidate| is_box_bottom(candidate, width))
        {
            let content_start = index + 1;
            let content_end = bottom;
            let visible_start = content_start.max(offset);
            let visible_end = content_end.min(offset + viewport.height as usize);
            if visible_start < visible_end && width > 2 {
                let inner = Rect::new(
                    viewport.x.saturating_add(1),
                    viewport
                        .y
                        .saturating_add(visible_start.saturating_sub(offset) as u16),
                    width.saturating_sub(2).min(u16::MAX as usize) as u16,
                    (visible_end - visible_start).min(u16::MAX as usize) as u16,
                );
                hit_map.push_selection_region(inner.intersection(viewport));
            }
            index = bottom + 1;
        } else {
            index += 1;
        }
    }
}

fn box_top_width(line: &Line<'static>) -> Option<usize> {
    let rounded = line_starts_with(line, BOX_TOP_LEFT) && line_ends_with(line, BOX_TOP_RIGHT);
    let thick = line_starts_with(line, THICK_TOP_LEFT) && line_ends_with(line, THICK_TOP_RIGHT);
    (rounded || thick).then(|| line_width(line))
}

fn is_box_middle(line: &Line<'static>, width: usize) -> bool {
    line_width(line) == width
        && ((line_starts_with(line, BOX_VERTICAL) && line_ends_with(line, BOX_VERTICAL))
            || (line_starts_with(line, THICK_VERTICAL) && line_ends_with(line, THICK_VERTICAL)))
}

fn is_box_bottom(line: &Line<'static>, width: usize) -> bool {
    line_width(line) == width
        && ((line_starts_with(line, BOX_BOTTOM_LEFT) && line_ends_with(line, BOX_BOTTOM_RIGHT))
            || (line_starts_with(line, THICK_BOTTOM_LEFT)
                && line_ends_with(line, THICK_BOTTOM_RIGHT)))
}

fn line_width(line: &Line<'static>) -> usize {
    line.spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum()
}

fn line_starts_with(line: &Line<'static>, prefix: &str) -> bool {
    line.spans
        .first()
        .is_some_and(|span| span.content.starts_with(prefix))
}

fn line_ends_with(line: &Line<'static>, suffix: &str) -> bool {
    line.spans
        .last()
        .is_some_and(|span| span.content.ends_with(suffix))
}

#[expect(
    clippy::too_many_arguments,
    reason = "box drawing primitive with orthogonal styling parameters"
)]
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
    let border_style = if focused {
        Style::default()
            .fg(border_color)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(border_color)
    };
    let (top_left, top_right, bottom_left, bottom_right, vertical, horizontal) = if focused {
        (
            THICK_TOP_LEFT,
            THICK_TOP_RIGHT,
            THICK_BOTTOM_LEFT,
            THICK_BOTTOM_RIGHT,
            THICK_VERTICAL,
            THICK_HORIZONTAL,
        )
    } else {
        (
            BOX_TOP_LEFT,
            BOX_TOP_RIGHT,
            BOX_BOTTOM_LEFT,
            BOX_BOTTOM_RIGHT,
            BOX_VERTICAL,
            BOX_HORIZONTAL,
        )
    };
    if width < 4 {
        let mut output = vec![Line::from(Span::styled(
            narrow_horizontal(width, top_left, top_right, horizontal),
            border_style,
        ))];
        for _ in &lines {
            output.push(Line::from(Span::styled(
                narrow_vertical(width, vertical),
                border_style,
            )));
        }
        output.push(Line::from(Span::styled(
            narrow_horizontal(width, bottom_left, bottom_right, horizontal),
            border_style,
        )));
        return output;
    }
    let title_color = tone_color(tone, theme).unwrap_or(if focused {
        theme.title
    } else {
        theme.text_muted
    });
    let top_line = build_box_top_line(
        title,
        badge,
        width,
        focused,
        (top_left, top_right, horizontal),
        border_style,
        title_color,
        theme,
    );
    let content_width = width - 4;
    let mut output = vec![top_line];
    for line in lines {
        for wrapped in wrap_spans(&line.spans, content_width) {
            let used = spans_display_width(&wrapped);
            let mut spans = vec![Span::styled(vertical, border_style), Span::raw(" ")];
            spans.extend(wrapped);
            spans.push(Span::raw(
                " ".repeat(content_width.saturating_sub(used) + 1),
            ));
            spans.push(Span::styled(vertical, border_style));
            output.push(Line::from(spans));
        }
    }
    output.push(Line::from(vec![
        Span::styled(bottom_left, border_style),
        Span::styled(horizontal.repeat(width.saturating_sub(2)), border_style),
        Span::styled(bottom_right, border_style),
    ]));
    output
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal helper constructing styled top border line"
)]
fn build_box_top_line(
    title: Option<&str>,
    badge: Option<&str>,
    width: usize,
    focused: bool,
    glyphs: (&str, &str, &str),
    border_style: Style,
    title_color: Color,
    theme: &Theme,
) -> Line<'static> {
    let (top_left, top_right, horizontal) = glyphs;
    let inner_width = width - 2;
    let title_text = title
        .filter(|title| !title.is_empty())
        .map(|title| format!(" {title} "));
    let default_active_badge = super::tr(super::strings::ACTIVE_BADGE);
    let active_badge = if focused && badge.is_none() {
        Some(default_active_badge.as_str())
    } else {
        badge
    };
    let badge_text = active_badge
        .filter(|badge| !badge.is_empty())
        .map(|badge| format!(" {badge} "));
    let (title_text, badge_text) = fit_top_labels(title_text, badge_text, inner_width);
    let title_width = title_text.as_deref().map_or(0, display_width);
    let badge_width = badge_text.as_deref().map_or(0, display_width);
    let filler_width = inner_width.saturating_sub(
        title_width + badge_width + usize::from(title_width > 0) + usize::from(badge_width > 0),
    );
    let mut top_spans = vec![Span::styled(top_left.to_owned(), border_style)];
    if title_width > 0 {
        top_spans.push(Span::styled(horizontal.to_owned(), border_style));
        top_spans.push(Span::styled(
            title_text.unwrap_or_default(),
            Style::default()
                .fg(title_color)
                .add_modifier(Modifier::BOLD),
        ));
    }
    top_spans.push(Span::styled(horizontal.repeat(filler_width), border_style));
    if badge_width > 0 {
        top_spans.push(Span::styled(
            badge_text.unwrap_or_default(),
            Style::default().fg(theme.accent_secondary),
        ));
        top_spans.push(Span::styled(horizontal.to_owned(), border_style));
    }
    top_spans.push(Span::styled(top_right.to_owned(), border_style));
    exact_line(top_spans, width, border_style)
}

fn narrow_horizontal(width: usize, left: &str, right: &str, horizontal: &str) -> String {
    if width == 1 {
        left.to_owned()
    } else {
        format!(
            "{left}{}{right}",
            horizontal.repeat(width.saturating_sub(2))
        )
    }
}

fn narrow_vertical(width: usize, vertical: &str) -> String {
    match width {
        1 => vertical.to_owned(),
        2 => format!("{vertical}{vertical}"),
        _ => format!("{vertical} {vertical}"),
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

fn exact_line(spans: Vec<Span<'static>>, width: usize, padding_style: Style) -> Line<'static> {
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
