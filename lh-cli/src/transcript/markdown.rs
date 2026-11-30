use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use unicode_width::UnicodeWidthChar;

use super::rendered_line::RenderedLine;
use crate::{
    theme::Theme,
    ui::glyphs::{CONTENT_GUTTER, HAIRLINE},
};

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
            out.push(render_code_fence_top(raw, lang, width, theme));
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
            let heading_display = if level == 3 {
                heading_text.to_uppercase()
            } else {
                heading_text.to_owned()
            };
            let wrapped = wrap_with_joins(&heading_display, width);
            let mut heading_line_count = 0usize;
            for (pos, (segment, join)) in wrapped.into_iter().enumerate() {
                let source = if pos == 0 {
                    format!("{} {segment}", "#".repeat(level))
                } else {
                    segment.clone()
                };
                out.push(render_inline_line(&segment, &source, "", style, 0, join, theme));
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

        if let Some(quote_rest) = trimmed.strip_prefix("> ").or_else(|| {
            if trimmed == ">" { Some("") } else { None }
        }) {
            let quote_style = Style::default()
                .fg(theme.text_muted)
                .add_modifier(Modifier::ITALIC);
            for (pos, (segment, join)) in wrap_with_joins(quote_rest, width.saturating_sub(2).max(1))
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
                    &segment,
                    &source,
                    prefix,
                    base,
                    gutter,
                    join,
                    theme,
                ));
            }
            index += 1;
            continue;
        }

        let base = Style::default().fg(theme.text);
        for (segment, join) in wrap_with_joins(raw, width) {
            out.push(render_inline_line(&segment, &segment, "", base, 0, join, theme));
        }
        index += 1;
    }
    out
}

fn render_code_fence_top(raw: &str, lang: &str, width: usize, theme: &Theme) -> RenderedLine {
    let border = Style::default().fg(theme.border);
    let mut spans = vec![Span::styled("╭", border)];
    let mut used = 1usize;
    if !lang.is_empty() && width > 6 {
        let tag = format!("─ {} ", lang);
        let fitted = if display_width(&tag) > width.saturating_sub(2) {
            let mut clipped = String::new();
            let mut tag_width = 0usize;
            for ch in tag.chars() {
                let ch_width = char_display_width(ch);
                if tag_width + ch_width > width.saturating_sub(3) {
                    break;
                }
                clipped.push(ch);
                tag_width += ch_width;
            }
            clipped
        } else {
            tag
        };
        let tag_width = display_width(&fitted);
        spans.push(Span::styled(
            fitted,
            Style::default()
                .fg(theme.accent_secondary)
                .bg(theme.surface_raised)
                .add_modifier(Modifier::BOLD),
        ));
        used += tag_width;
    } else {
        spans.push(Span::styled(HAIRLINE, border));
        used += 1;
    }
    if used < width {
        spans.push(Span::styled(HAIRLINE.repeat(width - used), border));
    }
    RenderedLine::plain(Line::from(spans), raw.to_owned(), 0, None)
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
    let digits = rest.bytes().take_while(|byte| byte.is_ascii_digit()).count();
    if digits > 0 && digits <= 4 {
        let after_digits = &rest[digits..];
        if let Some(body) = after_digits.strip_prefix(". ") {
            return Some((indent, &rest[..digits + 1], body));
        }
    }
    None
}

fn is_table_row(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.contains('|') && trimmed.split('|').count() >= 3
}

fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim().trim_matches('|');
    if trimmed.is_empty() {
        return false;
    }
    trimmed.split('|').all(|cell| {
        let c = cell.trim();
        !c.is_empty() && c.bytes().all(|b| matches!(b, b'-' | b':' | b' ')) && c.contains('-')
    })
}

fn is_table_start(lines: &[&str], index: usize) -> bool {
    index + 1 < lines.len() && is_table_row(lines[index]) && is_table_separator(lines[index + 1])
}

fn split_table_cells(row: &str) -> Vec<String> {
    let trimmed = row.trim();
    let inner = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    inner
        .split('|')
        .map(|cell| cell.trim().to_owned())
        .collect()
}

fn render_table(rows: &[&str], width: usize, theme: &Theme) -> Vec<RenderedLine> {
    let parsed: Vec<Vec<String>> = rows.iter().map(|row| split_table_cells(row)).collect();
    let col_count = parsed.iter().map(Vec::len).max().unwrap_or(0);
    if col_count == 0 {
        return Vec::new();
    }
    let mut col_widths = vec![3usize; col_count];
    for (row_idx, cells) in parsed.iter().enumerate() {
        if row_idx == 1 {
            continue;
        }
        for (col, cell) in cells.iter().enumerate() {
            col_widths[col] = col_widths[col].max(display_width(cell));
        }
    }
    let borders_total = col_count * 3 + 1;
    let avail = width.saturating_sub(borders_total).max(col_count * 3);
    let sum_widths: usize = col_widths.iter().sum();
    if sum_widths > avail {
        for w in &mut col_widths {
            *w = ((*w * avail) / sum_widths).max(3);
        }
    }

    let mut out = Vec::new();
    let border_for = |left: &str, middle: &str, right: &str| {
        let mut border = String::new();
        for (col, w) in col_widths.iter().enumerate() {
            border.push_str(if col == 0 { left } else { middle });
            border.push_str(&HAIRLINE.repeat(*w + 2));
        }
        border.push_str(right);
        border
    };
    out.push(RenderedLine::plain(
        Line::from(Span::styled(
            border_for("╭", "┬", "╮"),
            Style::default().fg(theme.border),
        )),
        String::new(),
        0,
        None,
    ));
    for (row_idx, raw) in rows.iter().enumerate() {
        if row_idx == 1 {
            let mut sep = String::new();
            for (col, w) in col_widths.iter().enumerate() {
                sep.push_str(if col == 0 { "├─" } else { "─┼─" });
                sep.push_str(&"─".repeat(*w));
            }
            sep.push_str("─┤");
            out.push(RenderedLine::plain(
                Line::from(Span::styled(sep, Style::default().fg(theme.border))),
                (*raw).to_owned(),
                0,
                None,
            ));
            continue;
        }
        let cells = &parsed[row_idx];
        let cell_style = if row_idx == 0 {
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        let mut spans = Vec::new();
        for (col, w) in col_widths.iter().enumerate() {
            spans.push(Span::styled(
                if col == 0 { "│ " } else { " │ " },
                Style::default().fg(theme.border),
            ));
            let cell = cells.get(col).map(String::as_str).unwrap_or("");
            spans.extend(fit_inline_cell(cell, *w, cell_style, theme));
        }
        spans.push(Span::styled(" │", Style::default().fg(theme.border)));
        out.push(RenderedLine::plain(
            Line::from(spans),
            (*raw).to_owned(),
            0,
            None,
        ));
    }
    out.push(RenderedLine::plain(
        Line::from(Span::styled(
            border_for("╰", "┴", "╯"),
            Style::default().fg(theme.border),
        )),
        String::new(),
        0,
        None,
    ));
    out
}

fn fit_inline_cell(text: &str, width: usize, base: Style, theme: &Theme) -> Vec<Span<'static>> {
    let rendered = render_inline_line(text, text, "", base, 0, None, theme);
    let mut spans = Vec::new();
    let mut used = 0usize;
    for span in rendered.line.spans {
        if used >= width {
            break;
        }
        let remaining = width - used;
        let content = span.content.as_ref();
        if display_width(content) <= remaining {
            used += display_width(content);
            spans.push(span);
        } else {
            let mut clipped = String::new();
            let mut clipped_width = 0usize;
            for ch in content.chars() {
                let ch_width = char_display_width(ch);
                if clipped_width + ch_width > remaining.saturating_sub(1) {
                    break;
                }
                clipped.push(ch);
                clipped_width += ch_width;
            }
            clipped.push('…');
            used += display_width(&clipped);
            spans.push(Span::styled(clipped, span.style));
        }
    }
    if used < width {
        spans.push(Span::raw(" ".repeat(width - used)));
    }
    spans
}

fn render_inline_line(
    display_src: &str,
    full_source: &str,
    prefix: &str,
    base: Style,
    gutter_cols: usize,
    join: Option<&'static str>,
    theme: &Theme,
) -> RenderedLine {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut col_map: Vec<usize> = Vec::new();
    if !prefix.is_empty() {
        let prefix_style = if prefix == CONTENT_GUTTER {
            Style::default().fg(theme.text_faint)
        } else {
            Style::default().fg(theme.accent)
        };
        spans.push(Span::styled(prefix.to_owned(), prefix_style));
        col_map.resize(gutter_cols, 0);
    }
    let source_offset = full_source
        .len()
        .saturating_sub(display_src.len());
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
            push_mapped_span(&mut spans, &mut col_map, content, style, source_offset + pos + 1);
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
            push_mapped_span(&mut spans, &mut col_map, label, style, source_offset + pos + 1);
            let url_text = format!(" ({url})");
            push_mapped_span(
                &mut spans,
                &mut col_map,
                &url_text,
                Style::default().fg(theme.text_faint),
                source_offset + url_start.saturating_sub(1),
            );
            pos += close_bracket + 3 + close_paren + 1;
            continue;
        }
        let next_special = find_next_special(display_src, pos + 1);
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
    col_map: &mut Vec<usize>,
    content: &str,
    style: Style,
    source_start: usize,
) {
    if content.is_empty() {
        return;
    }
    let expanded = content.replace('\t', "    ");
    for (byte_rel, ch) in content.char_indices() {
        let w = char_display_width(ch).max(1);
        for _ in 0..w {
            col_map.push(source_start + byte_rel);
        }
    }
    spans.push(Span::styled(expanded, style));
}
