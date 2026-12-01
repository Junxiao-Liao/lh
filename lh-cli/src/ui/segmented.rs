use ratatui::{
    style::{Color, Modifier, Style},
    text::Span,
};

use crate::{theme::Theme, transcript::display_width};

pub struct RenderedSegmented {
    pub spans: Vec<Span<'static>>,
    pub ranges: Vec<(usize, usize, usize)>,
}

pub fn render_segmented(
    options: &[&str],
    selected: usize,
    focused: bool,
    theme: &Theme,
) -> Vec<Span<'static>> {
    render_segmented_with_hits(options, selected, focused, theme).spans
}

pub fn render_segmented_with_hits(
    options: &[&str],
    selected: usize,
    focused: bool,
    theme: &Theme,
) -> RenderedSegmented {
    let mut spans = Vec::new();
    let mut ranges = Vec::new();
    let mut column = 0usize;

    for (index, option) in options.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw("  "));
            column += 2;
        }
        let start = column;
        if index == selected {
            let (text, style) = if focused {
                (
                    format!(" {option} "),
                    Style::default()
                        .fg(theme.pill_active_fg)
                        .bg(theme.pill_active_bg)
                        .add_modifier(Modifier::BOLD),
                )
            } else {
                let mut style = Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD);
                if theme.surface_raised != Color::Reset {
                    style = style.bg(theme.surface_raised);
                }
                (format!("[{option}]"), style)
            };
            column += display_width(&text);
            spans.push(Span::styled(text, style));
        } else {
            let text = if focused {
                (*option).to_owned()
            } else {
                format!("[{option}]")
            };
            column += display_width(&text);
            spans.push(Span::styled(text, Style::default().fg(theme.text_muted)));
        }
        ranges.push((start, column, index));
    }
    RenderedSegmented { spans, ranges }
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
