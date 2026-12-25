use ratatui::{
    style::{Color, Modifier, Style},
    text::Span,
};

use crate::{theme::Theme, transcript::display_width, ui::filled_style};

const SEGMENT_GAP: &str = "  ";

#[derive(Default)]
pub struct RenderedSegmented {
    pub spans: Vec<Span<'static>>,
    pub ranges: Vec<(usize, usize, usize)>,
}

pub fn render_segmented_with_hits(
    options: &[&str],
    selected: usize,
    focused: bool,
    theme: &Theme,
) -> RenderedSegmented {
    render_segmented_rows(options, selected, focused, usize::MAX, theme)
        .into_iter()
        .next()
        .unwrap_or_default()
}

pub fn render_segmented_rows(
    options: &[&str],
    selected: usize,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Vec<RenderedSegmented> {
    let segments = options
        .iter()
        .enumerate()
        .map(|(index, option)| segment(option, index == selected, focused, theme));
    lay_out_segments(segments, width)
}

pub fn lay_out_segments(
    segments: impl Iterator<Item = Span<'static>>,
    width: usize,
) -> Vec<RenderedSegmented> {
    let mut rows: Vec<RenderedSegmented> = Vec::new();
    for (index, segment) in segments.enumerate() {
        let segment_width = display_width(&segment.content);
        let next_start = rows
            .last()
            .and_then(|row| row.ranges.last())
            .map(|(_, end, _)| end + SEGMENT_GAP.len())
            .filter(|start| start + segment_width <= width);
        let start = next_start.unwrap_or(0);
        if next_start.is_none() {
            rows.push(RenderedSegmented::default());
        }
        if let Some(row) = rows.last_mut() {
            if start > 0 {
                row.spans.push(Span::raw(SEGMENT_GAP));
            }
            row.spans.push(segment);
            row.ranges.push((start, start + segment_width, index));
        }
    }
    rows
}

fn segment(option: &str, selected: bool, focused: bool, theme: &Theme) -> Span<'static> {
    let raised = Style::default()
        .fg(theme.text_strong)
        .add_modifier(Modifier::BOLD);
    match (selected, focused) {
        (true, true) => Span::styled(format!(" {option} "), filled_style(theme)),
        (true, false) if theme.surface_raised != Color::Reset => {
            Span::styled(format!("[{option}]"), raised.bg(theme.surface_raised))
        }
        (true, false) => Span::styled(format!("[{option}]"), raised),
        (false, true) => Span::styled(option.to_owned(), Style::default().fg(theme.text_muted)),
        (false, false) => {
            Span::styled(format!("[{option}]"), Style::default().fg(theme.text_muted))
        }
    }
}

pub fn render_chip_group(
    label: &str,
    options: &[&str],
    selected: usize,
    toggle_key: Option<&str>,
    theme: &Theme,
) -> Vec<Span<'static>> {
    render_chip_group_with_hits(label, options, selected, toggle_key, theme).spans
}

pub fn render_chip_group_with_hits(
    label: &str,
    options: &[&str],
    selected: usize,
    toggle_key: Option<&str>,
    theme: &Theme,
) -> RenderedSegmented {
    let mut spans = Vec::new();
    let mut column = 0usize;
    if !label.is_empty() {
        spans.push(Span::styled(
            label.to_owned(),
            Style::default().fg(theme.text_muted),
        ));
        column += display_width(label);
        if !options.is_empty() {
            spans.push(Span::raw("  "));
            column += 2;
        }
    }
    let segmented = render_segmented_with_hits(options, selected, true, theme);
    let offset = column;
    spans.extend(segmented.spans);
    let ranges: Vec<(usize, usize, usize)> = segmented
        .ranges
        .into_iter()
        .map(|(start, end, index)| (start + offset, end + offset, index))
        .collect();
    if let Some(key) = toggle_key.filter(|text| !text.is_empty()) {
        spans.push(Span::raw("   "));
        spans.push(Span::styled(
            key.to_owned(),
            Style::default().fg(theme.text_faint),
        ));
    }
    RenderedSegmented { spans, ranges }
}
