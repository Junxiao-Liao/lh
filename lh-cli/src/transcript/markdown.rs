use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::{
    theme::Theme,
    ui::glyphs::{CONTENT_GUTTER, HAIRLINE},
};

pub use crate::ui::text::{char_display_width, display_width, wrap_line, wrap_with_joins};

use super::{
    rendered_line::RenderedLine,
    table::{is_table_row, is_table_start, render_table},
};

pub fn markdown_lines(text: &str, width: usize) -> Vec<String> {
    let theme = crate::theme::default_theme();
    render_markdown(text, width, &theme)
        .into_iter()
        .map(|rendered| {
            rendered
                .line
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect()
}

pub fn render_markdown(text: &str, width: usize, theme: &Theme) -> Vec<RenderedLine> {
    let width = width.max(12);
    let raw_lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut index = 0usize;
    while index < raw_lines.len() {
        let raw = raw_lines[index];
        let trimmed = raw.trim_start();
        if let Some(lang_rest) = trimmed.strip_prefix("```") {
            let lang = lang_rest.trim();
            out.extend(render_code_fence_top(raw, lang, width, theme));
            index += 1;
            while index < raw_lines.len() {
                let code_line = raw_lines[index];
                if code_line.trim_start().starts_with("```") {
                    out.push(render_code_fence_bottom(code_line, width, theme));
                    index += 1;
                    break;
                }
                for (segment, join) in wrap_with_joins(code_line, width.saturating_sub(2).max(1)) {
                    let expanded = segment.replace('\t', "    ");
                    let line = Line::from(vec![
                        Span::styled(CONTENT_GUTTER, Style::default().fg(theme.text_faint)),
                        Span::styled(
                            expanded,
                            Style::default()
                                .fg(theme.text_strong)
                                .bg(theme.surface_raised),
                        ),
                    ]);
                    out.push(RenderedLine::plain(line, segment, 2, join));
                }
                index += 1;
            }
            continue;
        }

        if is_table_start(&raw_lines, index) {
            let table_start = index;
            while index < raw_lines.len() && is_table_row(raw_lines[index]) {
                index += 1;
            }
            out.extend(render_table(&raw_lines[table_start..index], width, theme));
            continue;
        }

        if trimmed.is_empty() {
            out.push(RenderedLine::empty());
            index += 1;
            continue;
        }

        if is_horizontal_rule(trimmed) {
            let rule = HAIRLINE.repeat(width);
            let line = Line::from(Span::styled(rule, Style::default().fg(theme.border)));
            out.push(RenderedLine::plain(line, raw.to_owned(), 0, None));
            index += 1;
            continue;
        }

        if let Some((level, heading_text)) = parse_heading(trimmed) {
            let style = match level {
                1 => Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
                2 => Style::default()
                    .fg(theme.accent_secondary)
                    .add_modifier(Modifier::BOLD),
                3 => Style::default()
                    .fg(theme.title)
                    .add_modifier(Modifier::BOLD),
                4 => Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD),
                5 => Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD | Modifier::ITALIC),
                _ => Style::default()
                    .fg(theme.text_muted)
                    .add_modifier(Modifier::BOLD),
            };
            let wrapped = wrap_with_joins(heading_text, width);
            let mut heading_line_count = 0usize;
            for (pos, (segment, join)) in wrapped.into_iter().enumerate() {
                let source = if pos == 0 {
                    format!("{} {segment}", "#".repeat(level))
                } else {
                    segment.clone()
                };
                let mut rendered = render_inline_line(&segment, &source, "", style, 0, join, theme);
                if level == 3 {
                    uppercase_rendered_line(&mut rendered);
                }
                out.push(rendered);
                heading_line_count += 1;
            }
            if level == 1 && heading_line_count > 0 {
                let rule = HAIRLINE.repeat(width);
                out.push(RenderedLine::plain(
                    Line::from(Span::styled(rule, Style::default().fg(theme.border))),
                    String::new(),
                    0,
                    None,
                ));
            }
            index += 1;
            continue;
        }

        if let Some(quote_rest) = trimmed
            .strip_prefix("> ")
            .or_else(|| if trimmed == ">" { Some("") } else { None })
        {
            let quote_style = Style::default()
                .fg(theme.text_muted)
                .add_modifier(Modifier::ITALIC);
            for (pos, (segment, join)) in
                wrap_with_joins(quote_rest, width.saturating_sub(2).max(1))
                    .into_iter()
                    .enumerate()
            {
                let source = if pos == 0 {
                    format!("> {segment}")
                } else {
                    segment.clone()
                };
                out.push(render_inline_line(
                    &segment,
                    &source,
                    CONTENT_GUTTER,
                    quote_style,
                    2,
                    join,
                    theme,
                ));
            }
            index += 1;
            continue;
        }

        if let Some((indent, marker, body)) = parse_list_item(raw) {
            let display_prefix = format!("{indent}{marker} ");
            let cont_prefix = " ".repeat(display_width(&display_prefix));
            let gutter = display_width(&display_prefix);
            let avail = width.saturating_sub(gutter).max(8);
            let base = Style::default().fg(theme.text);
            for (pos, (segment, join)) in wrap_with_joins(body, avail).into_iter().enumerate() {
                let prefix = if pos == 0 {
                    display_prefix.as_str()
                } else {
                    cont_prefix.as_str()
                };
                let source = if pos == 0 {
                    format!("{indent}{marker} {segment}")
                } else {
                    segment.clone()
                };
                out.push(render_inline_line(
                    &segment, &source, prefix, base, gutter, join, theme,
                ));
            }
            index += 1;
            continue;
        }

        let base = Style::default().fg(theme.text);
        for (segment, join) in wrap_with_joins(raw, width) {
            out.push(render_inline_line(
                &segment, &segment, "", base, 0, join, theme,
            ));
        }
        index += 1;
    }
    out
}

fn render_code_fence_top(raw: &str, lang: &str, width: usize, theme: &Theme) -> Vec<RenderedLine> {
    let border = Style::default().fg(theme.border);
    let lang_style = Style::default()
        .fg(theme.accent_secondary)
        .bg(theme.surface_raised)
        .add_modifier(Modifier::BOLD);
    if !lang.is_empty() && width > 6 {
        let tag = format!("─ {lang} ");
        let tag_width = display_width(&tag);
        if tag_width <= width.saturating_sub(2) {
            let mut spans = vec![Span::styled("╭", border), Span::styled(tag, lang_style)];
            let used = 1 + tag_width;
            if used < width {
                spans.push(Span::styled(HAIRLINE.repeat(width - used), border));
            }
            return vec![RenderedLine::plain(
                Line::from(spans),
                raw.to_owned(),
                0,
                None,
            )];
        }
        let mut lines = vec![RenderedLine::plain(
            Line::from(vec![
                Span::styled("╭", border),
                Span::styled(HAIRLINE.repeat(width.saturating_sub(1)), border),
            ]),
            raw.to_owned(),
            0,
            None,
        )];
        for segment in wrap_line(lang, width.saturating_sub(2).max(1)) {
            lines.push(RenderedLine::plain(
                Line::from(vec![
                    Span::styled(CONTENT_GUTTER, Style::default().fg(theme.text_faint)),
                    Span::styled(segment, lang_style),
                ]),
                String::new(),
                2,
                Some(""),
            ));
        }
        return lines;
    }
    let mut spans = vec![Span::styled("╭", border), Span::styled(HAIRLINE, border)];
    if width > 2 {
        spans.push(Span::styled(HAIRLINE.repeat(width - 2), border));
    }
    vec![RenderedLine::plain(
        Line::from(spans),
        raw.to_owned(),
        0,
        None,
    )]
}

fn render_code_fence_bottom(raw: &str, width: usize, theme: &Theme) -> RenderedLine {
    let label = format!("╰{}", "─".repeat(width.saturating_sub(1)));
    let line = Line::from(Span::styled(label, Style::default().fg(theme.border)));
    RenderedLine::plain(line, raw.to_owned(), 0, None)
}

fn parse_heading(trimmed: &str) -> Option<(usize, &str)> {
    let hashes = trimmed.bytes().take_while(|byte| *byte == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = trimmed[hashes..].strip_prefix(' ')?;
    Some((hashes, rest.trim()))
}

fn is_horizontal_rule(trimmed: &str) -> bool {
    let bytes: Vec<u8> = trimmed
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    bytes.len() >= 3
        && (bytes.iter().all(|b| *b == b'-')
            || bytes.iter().all(|b| *b == b'*')
            || bytes.iter().all(|b| *b == b'_'))
}

fn parse_list_item(raw: &str) -> Option<(&str, &str, &str)> {
    let indent_bytes = raw.bytes().take_while(|byte| *byte == b' ').count();
    let indent = &raw[..indent_bytes];
    let rest = &raw[indent_bytes..];
    for marker in ["-", "*", "+"] {
        if let Some(after) = rest.strip_prefix(marker)
            && let Some(body) = after.strip_prefix(' ')
        {
            return Some((indent, marker, body));
        }
    }
    let digits = rest
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if digits > 0 && digits <= 4 {
        let after_digits = &rest[digits..];
        if let Some(body) = after_digits.strip_prefix(". ") {
            return Some((indent, &rest[..digits + 1], body));
        }
    }
    None
}

pub(super) fn render_inline_line(
    display_src: &str,
    full_source: &str,
    prefix: &str,
    base: Style,
    gutter_cols: usize,
    join: Option<&'static str>,
    theme: &Theme,
) -> RenderedLine {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut col_map: Vec<(usize, usize)> = Vec::new();
    if !prefix.is_empty() {
        let prefix_style = if prefix == CONTENT_GUTTER {
            Style::default().fg(theme.text_faint)
        } else {
            Style::default().fg(theme.accent)
        };
        spans.push(Span::styled(prefix.to_owned(), prefix_style));
        col_map.resize(gutter_cols, (0, 0));
    }
    let source_offset = full_source.len().saturating_sub(display_src.len());
    let mut pos = 0usize;
    let bytes = display_src.as_bytes();
    while pos < display_src.len() {
        if bytes[pos] == b'`'
            && let Some(end_rel) = display_src[pos + 1..].find('`')
        {
            let content = &display_src[pos + 1..pos + 1 + end_rel];
            let style = Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD);
            push_mapped_span(
                &mut spans,
                &mut col_map,
                content,
                style,
                source_offset + pos + 1,
            );
            pos += end_rel + 2;
            continue;
        }
        if display_src[pos..].starts_with("**")
            && let Some(end_rel) = display_src[pos + 2..].find("**")
            && end_rel > 0
        {
            let content = &display_src[pos + 2..pos + 2 + end_rel];
            push_mapped_span(
                &mut spans,
                &mut col_map,
                content,
                base.add_modifier(Modifier::BOLD),
                source_offset + pos + 2,
            );
            pos += end_rel + 4;
            continue;
        }
        if bytes[pos] == b'*'
            && !display_src[pos..].starts_with("**")
            && let Some(end_rel) = display_src[pos + 1..].find('*')
            && end_rel > 0
        {
            let content = &display_src[pos + 1..pos + 1 + end_rel];
            push_mapped_span(
                &mut spans,
                &mut col_map,
                content,
                base.add_modifier(Modifier::ITALIC),
                source_offset + pos + 1,
            );
            pos += end_rel + 2;
            continue;
        }
        if bytes[pos] == b'['
            && let Some(close_bracket) = display_src[pos + 1..].find("](")
            && let Some(close_paren) = display_src[pos + 1 + close_bracket + 2..].find(')')
        {
            let label = &display_src[pos + 1..pos + 1 + close_bracket];
            let url_start = pos + close_bracket + 3;
            let url = &display_src[url_start..url_start + close_paren];
            let style = Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::UNDERLINED);
            push_mapped_span(
                &mut spans,
                &mut col_map,
                label,
                style,
                source_offset + pos + 1,
            );
            let url_source_start = source_offset + url_start;
            let mut url_text = String::from(" (");
            url_text.push_str(url);
            url_text.push(')');
            col_map.push((url_source_start, url_source_start));
            col_map.push((url_source_start, url_source_start));
            for (byte_rel, url_ch) in url.char_indices() {
                let byte = url_source_start + byte_rel;
                let byte_end = byte + url_ch.len_utf8();
                let width = char_display_width(url_ch);
                if width == 0 {
                    if let Some(last) = col_map.last_mut() {
                        last.1 = byte_end;
                    }
                    continue;
                }
                for _ in 0..width {
                    col_map.push((byte, byte_end));
                }
            }
            let url_end = url_source_start + url.len();
            col_map.push((url_end, url_end));
            spans.push(Span::styled(
                url_text,
                Style::default().fg(theme.text_faint),
            ));
            pos += close_bracket + 3 + close_paren + 1;
            continue;
        }
        let char_len = display_src[pos..].chars().next().map_or(1, char::len_utf8);
        let next_special = find_next_special(display_src, pos + char_len);
        let chunk = &display_src[pos..next_special];
        push_mapped_span(&mut spans, &mut col_map, chunk, base, source_offset + pos);
        pos = next_special;
    }
    RenderedLine::mapped(
        Line::from(spans),
        full_source.to_owned(),
        gutter_cols,
        join,
        col_map,
    )
}

fn uppercase_rendered_line(rendered: &mut RenderedLine) {
    let mut new_map = Vec::with_capacity(rendered.col_to_source_range.len());
    let mut cursor = 0usize;
    let mut new_spans = Vec::with_capacity(rendered.line.spans.len());
    for span in &rendered.line.spans {
        let mut upper = String::new();
        for ch in span.content.chars() {
            let width = char_display_width(ch);
            let range = if width == 0 {
                (0, 0)
            } else {
                let value = rendered
                    .col_to_source_range
                    .get(cursor)
                    .copied()
                    .unwrap_or((0, 0));
                cursor += width;
                value
            };
            for up in ch.to_uppercase() {
                if width > 0 {
                    for _ in 0..char_display_width(up) {
                        new_map.push(range);
                    }
                }
                upper.push(up);
            }
        }
        new_spans.push(Span::styled(upper, span.style));
    }
    rendered.line = Line::from(new_spans);
    rendered.col_to_source_range = new_map;
}

fn find_next_special(text: &str, start: usize) -> usize {
    for (rel, ch) in text[start..].char_indices() {
        if matches!(ch, '`' | '*' | '[') {
            return start + rel;
        }
    }
    text.len()
}

fn push_mapped_span(
    spans: &mut Vec<Span<'static>>,
    col_map: &mut Vec<(usize, usize)>,
    content: &str,
    style: Style,
    source_start: usize,
) {
    if content.is_empty() {
        return;
    }
    let expanded = content.replace('\t', "    ");
    for (byte_rel, ch) in content.char_indices() {
        let byte = source_start + byte_rel;
        let byte_end = byte + ch.len_utf8();
        let width = char_display_width(ch);
        if width == 0 {
            if let Some(last) = col_map.last_mut() {
                last.1 = byte_end;
            }
            continue;
        }
        for _ in 0..width {
            col_map.push((byte, byte_end));
        }
    }
    spans.push(Span::styled(expanded, style));
}
