use ratatui::{style::Style, text::Span};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::glyphs::ELLIPSIS;

pub fn char_display_width(character: char) -> usize {
    if character == '\t' {
        4
    } else {
        character.width().unwrap_or(0)
    }
}

pub fn grapheme_display_width(grapheme: &str) -> usize {
    if grapheme == "\t" {
        4
    } else if grapheme.contains(char::is_control) {
        0
    } else {
        UnicodeWidthStr::width(grapheme)
    }
}

pub fn display_width(text: &str) -> usize {
    text.graphemes(true).map(grapheme_display_width).sum()
}

pub fn spans_display_width(spans: &[Span<'_>]) -> usize {
    spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum()
}

pub fn wrap_spans(spans: &[Span<'static>], width: usize) -> Vec<Vec<Span<'static>>> {
    if width == 0 {
        return vec![Vec::new()];
    }
    let has_control = spans
        .iter()
        .any(|span| span.content.contains('\n') || span.content.contains('\t'));
    if !has_control && spans_display_width(spans) <= width {
        return vec![spans.to_vec()];
    }

    let mut lines: Vec<Vec<Span<'static>>> = Vec::new();
    let mut current: Vec<(&str, Style)> = Vec::new();
    let mut current_width = 0usize;
    let mut last_space: Option<usize> = None;

    for span in spans {
        for raw_grapheme in span.content.graphemes(true) {
            if matches!(raw_grapheme, "\n" | "\r\n") {
                lines.push(collect_styled_graphemes(&current));
                current.clear();
                current_width = 0;
                last_space = None;
                continue;
            }
            let repeat_count = if raw_grapheme == "\t" { 4 } else { 1 };
            let grapheme = if raw_grapheme == "\t" {
                " "
            } else {
                raw_grapheme
            };
            let char_w = grapheme_display_width(grapheme);
            for _ in 0..repeat_count {
                if current_width + char_w > width && !current.is_empty() {
                    if let Some(space) = last_space {
                        lines.push(collect_styled_graphemes(
                            current.get(..space).unwrap_or(&[]),
                        ));
                        let remainder = current.get(space + 1..).unwrap_or(&[]).to_vec();
                        current = remainder;
                        current_width = current
                            .iter()
                            .map(|(grapheme, _)| grapheme_display_width(grapheme))
                            .sum();
                        last_space = current.iter().rposition(|(grapheme, _)| *grapheme == " ");
                        while current_width + char_w > width && !current.is_empty() {
                            lines.push(collect_styled_graphemes(&current));
                            current.clear();
                            current_width = 0;
                            last_space = None;
                        }
                    } else {
                        lines.push(collect_styled_graphemes(&current));
                        current.clear();
                        current_width = 0;
                        last_space = None;
                    }
                }
                if grapheme == " " {
                    last_space = Some(current.len());
                }
                current.push((grapheme, span.style));
                current_width += char_w;
            }
        }
    }
    lines.push(collect_styled_graphemes(&current));
    lines
}

fn collect_styled_graphemes(parts: &[(&str, Style)]) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut active_style: Option<Style> = None;
    let mut buffer = String::new();
    for &(grapheme, style) in parts {
        if active_style == Some(style) {
            buffer.push_str(grapheme);
        } else {
            if let Some(prev_style) = active_style
                && !buffer.is_empty()
            {
                spans.push(Span::styled(std::mem::take(&mut buffer), prev_style));
            }
            active_style = Some(style);
            buffer.push_str(grapheme);
        }
    }
    if let Some(style) = active_style
        && !buffer.is_empty()
    {
        spans.push(Span::styled(buffer, style));
    }
    spans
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
    for grapheme in text.graphemes(true) {
        let cw = grapheme_display_width(grapheme);
        if used + cw > limit {
            break;
        }
        out.push_str(grapheme);
        used += cw;
    }
    out.push_str(ELLIPSIS);
    out
}

pub fn truncate_start(text: &str, max_width: usize) -> String {
    if display_width(text) <= max_width {
        return text.to_owned();
    }
    let mut room = max_width.saturating_sub(display_width(ELLIPSIS));
    let mut kept: Vec<&str> = text
        .graphemes(true)
        .rev()
        .take_while(|grapheme| {
            let width = grapheme_display_width(grapheme);
            let fits = width <= room;
            room = room.saturating_sub(width);
            fits
        })
        .collect();
    kept.reverse();
    format!("{ELLIPSIS}{}", kept.concat())
}

pub fn truncate_spans_ellipsis(spans: Vec<Span<'static>>, max_width: usize) -> Vec<Span<'static>> {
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
        for grapheme in span.content.graphemes(true) {
            let character_width = grapheme_display_width(grapheme);
            if used + character_width > limit {
                clipped = true;
                break;
            }
            text.push_str(grapheme);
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

pub fn wrap_line(text: &str, width: usize) -> Vec<String> {
    wrap_with_joins(text, width)
        .into_iter()
        .map(|(segment, _)| segment)
        .collect()
}

pub fn wrap_metadata(text: &str, width: usize) -> Vec<String> {
    wrap_metadata_with_joins(text, width)
        .into_iter()
        .map(|(segment, _)| segment)
        .collect()
}

pub fn wrap_metadata_with_joins(text: &str, width: usize) -> Vec<(String, Option<&'static str>)> {
    const SEP: &str = " · ";
    if width == 0 || !text.contains(SEP) {
        return wrap_with_joins(text, width);
    }
    let sep_width = display_width(SEP);
    let mut lines: Vec<(String, Option<&'static str>)> = Vec::new();
    let mut current = String::new();
    let mut current_width = 0usize;
    let mut current_join: Option<&'static str> = None;
    let mut pending_join: Option<&'static str> = None;
    for part in text.split(SEP) {
        if part.is_empty() {
            continue;
        }
        let part_width = display_width(part);
        let fits_inline = !part.contains('\n')
            && !current.is_empty()
            && current_width + sep_width + part_width <= width;
        if fits_inline {
            current.push_str(SEP);
            current.push_str(part);
            current_width += sep_width + part_width;
            continue;
        }
        if !current.is_empty() {
            lines.push((std::mem::take(&mut current), current_join));
            pending_join = Some(SEP);
            current_width = 0;
        }
        let mut wrapped = wrap_with_joins(part, width);
        if let Some((last, last_join)) = wrapped.pop() {
            let mut is_first = true;
            for (seg, seg_join) in wrapped {
                let join = if is_first {
                    is_first = false;
                    pending_join.take().or(seg_join)
                } else {
                    seg_join
                };
                lines.push((seg, join));
            }
            current_join = if is_first {
                pending_join.take().or(last_join)
            } else {
                last_join
            };
            current_width = display_width(&last);
            current = last;
        }
    }
    if !current.is_empty() || lines.is_empty() {
        lines.push((current, current_join));
    }
    lines
}

pub fn wrap_with_joins(text: &str, width: usize) -> Vec<(String, Option<&'static str>)> {
    if width == 0 {
        return vec![(String::new(), None)];
    }
    let mut lines: Vec<(String, Option<&'static str>)> = Vec::new();
    let mut current = String::new();
    let mut current_width = 0usize;
    let mut last_space: Option<usize> = None;
    let mut pending_join: Option<&'static str> = None;
    for grapheme in text.graphemes(true) {
        if matches!(grapheme, "\n" | "\r\n") {
            lines.push((std::mem::take(&mut current), pending_join));
            current_width = 0;
            last_space = None;
            pending_join = None;
            continue;
        }
        let char_w = grapheme_display_width(grapheme);
        if current_width + char_w > width && !current.is_empty() {
            if let Some(space) = last_space {
                let remainder = current.get(space + 1..).unwrap_or("").to_owned();
                current.truncate(space);
                lines.push((std::mem::take(&mut current), pending_join));
                pending_join = Some(" ");
                current = remainder;
                current_width = display_width(&current);
                last_space = current.rfind(' ');
                while current_width + char_w > width && !current.is_empty() {
                    lines.push((std::mem::take(&mut current), pending_join));
                    pending_join = Some("");
                    current_width = 0;
                    last_space = None;
                }
            } else {
                lines.push((std::mem::take(&mut current), pending_join));
                pending_join = Some("");
                current_width = 0;
                last_space = None;
            }
        }
        if grapheme == " " {
            last_space = Some(current.len());
        }
        current.push_str(grapheme);
        current_width += char_w;
    }
    lines.push((current, pending_join));
    lines
}

pub fn on_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn format_tokens(tokens: u64) -> String {
    let scaled = |value: f64, unit: &str| {
        let digits = format!("{value:.1}");
        format!("{}{unit}", digits.strip_suffix(".0").unwrap_or(&digits))
    };
    match tokens {
        999_500.. => scaled(tokens as f64 / 1_000_000.0, "M"),
        9_950.. => format!("{}k", (tokens + 500) / 1000),
        1_000.. => scaled(tokens as f64 / 1000.0, "k"),
        _ => tokens.to_string(),
    }
}

pub fn format_duration_ms(duration_ms: u64) -> String {
    let seconds = duration_ms / 1000;
    match seconds {
        3600.. => format!("{}h {:02}m", seconds / 3600, seconds % 3600 / 60),
        60.. => format!("{}m {:02}s", seconds / 60, seconds % 60),
        _ => format!("{seconds}s"),
    }
}
