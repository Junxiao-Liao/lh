use ratatui::{style::Style, text::Span};
use unicode_width::UnicodeWidthChar;

use super::glyphs::ELLIPSIS;

pub fn char_display_width(character: char) -> usize {
    if character == '\t' {
        4
    } else {
        character.width().unwrap_or(0)
    }
}

pub fn display_width(text: &str) -> usize {
    text.chars().map(char_display_width).sum()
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
    let mut current: Vec<(char, Style)> = Vec::new();
    let mut current_width = 0usize;
    let mut last_space: Option<usize> = None;

    for span in spans {
        for raw_char in span.content.chars() {
            if raw_char == '\n' {
                lines.push(collect_styled_chars(&current));
                current.clear();
                current_width = 0;
                last_space = None;
                continue;
            }
            let repeat_count = if raw_char == '\t' { 4 } else { 1 };
            let character = if raw_char == '\t' { ' ' } else { raw_char };
            let char_w = char_display_width(character);
            for _ in 0..repeat_count {
                if current_width + char_w > width && !current.is_empty() {
                    if let Some(space) = last_space {
                        lines.push(collect_styled_chars(&current[..space]));
                        let remainder = current[space + 1..].to_vec();
                        current = remainder;
                        current_width = current
                            .iter()
                            .map(|(ch, _)| char_display_width(*ch))
                            .sum();
                        last_space = current.iter().rposition(|(ch, _)| *ch == ' ');
                        while current_width + char_w > width && !current.is_empty() {
                            lines.push(collect_styled_chars(&current));
                            current.clear();
                            current_width = 0;
                            last_space = None;
                        }
                    } else {
                        lines.push(collect_styled_chars(&current));
                        current.clear();
                        current_width = 0;
                        last_space = None;
                    }
                }
                if character == ' ' {
                    last_space = Some(current.len());
                }
                current.push((character, span.style));
                current_width += char_w;
            }
        }
    }
    lines.push(collect_styled_chars(&current));
    lines
}

fn collect_styled_chars(chars: &[(char, Style)]) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut active_style: Option<Style> = None;
    let mut buffer = String::new();
    for &(ch, style) in chars {
        if active_style == Some(style) {
            buffer.push(ch);
        } else {
            if let Some(prev_style) = active_style
                && !buffer.is_empty()
            {
                spans.push(Span::styled(std::mem::take(&mut buffer), prev_style));
            }
            active_style = Some(style);
            buffer.push(ch);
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
    for ch in text.chars() {
        let cw = char_display_width(ch);
        if used + cw > limit {
            break;
        }
        out.push(ch);
        used += cw;
    }
    out.push_str(ELLIPSIS);
    out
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
        for character in span.content.chars() {
            let character_width = char_display_width(character);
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

pub fn wrap_line(text: &str, width: usize) -> Vec<String> {
    wrap_with_joins(text, width)
        .into_iter()
        .map(|(segment, _)| segment)
        .collect()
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
    for character in text.chars() {
        if character == '\n' {
            lines.push((std::mem::take(&mut current), pending_join));
            current_width = 0;
            last_space = None;
            pending_join = None;
            continue;
        }
        let char_w = char_display_width(character);
        if current_width + char_w > width && !current.is_empty() {
            if let Some(space) = last_space {
                let remainder = current[space + 1..].to_owned();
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
        if character == ' ' {
            last_space = Some(current.len());
        }
        current.push(character);
        current_width += char_w;
    }
    lines.push((current, pending_join));
    lines
}
