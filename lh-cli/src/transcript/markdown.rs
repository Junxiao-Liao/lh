use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use unicode_segmentation::UnicodeSegmentation;

use crate::{
    theme::Theme,
    ui::{
        glyphs::{CONTENT_GUTTER, HAIRLINE},
        text::grapheme_display_width,
    },
};

pub use crate::ui::text::{char_display_width, display_width, wrap_line, wrap_with_joins};

use super::{
    code_fence::push_code_fence,
    rendered_line::{RenderedLine, extend_source_map},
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

pub(super) struct InlineLineSpec<'a> {
    pub display_src: &'a str,
    pub full_source: &'a str,
    pub prefix: &'a str,
    pub base: Style,
    pub gutter_cols: usize,
    pub join: Option<&'static str>,
}

pub fn render_markdown(text: &str, width: usize, theme: &Theme) -> Vec<RenderedLine> {
    let width = width.max(12);
    let raw_lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut index = 0usize;
    while let Some(&raw) = raw_lines.get(index) {
        let trimmed = raw.trim_start();
        if let Some(lang_rest) = trimmed.strip_prefix("```") {
            index = push_code_fence(&raw_lines, index, lang_rest.trim(), width, theme, &mut out);
            continue;
        }
        if is_table_start(&raw_lines, index) {
            let start = index;
            while raw_lines.get(index).is_some_and(|line| is_table_row(line)) {
                index += 1;
            }
            if let Some(slice) = raw_lines.get(start..index) {
                out.extend(render_table(slice, width, theme));
            }
            continue;
        }
        if trimmed.is_empty() {
            out.push(RenderedLine::empty());
        } else if is_horizontal_rule(trimmed) {
            let line = Line::from(Span::styled(
                HAIRLINE.repeat(width),
                Style::default().fg(theme.border),
            ));
            out.push(RenderedLine::plain(line, raw.to_owned(), 0, None));
        } else if let Some((level, heading_text)) = parse_heading(trimmed) {
            push_heading(level, heading_text, width, theme, &mut out);
        } else if let Some(quote_rest) = trimmed
            .strip_prefix("> ")
            .or_else(|| (trimmed == ">").then_some(""))
        {
            push_blockquote(quote_rest, width, theme, &mut out);
        } else if let Some((indent, marker, body)) = parse_list_item(raw) {
            push_list_item(indent, marker, body, width, theme, &mut out);
        } else {
            let base = Style::default().fg(theme.text);
            for (segment, join) in wrap_with_joins(raw, width) {
                out.push(render_inline_line(
                    &InlineLineSpec {
                        display_src: &segment,
                        full_source: &segment,
                        prefix: "",
                        base,
                        gutter_cols: 0,
                        join,
                    },
                    theme,
                ));
            }
        }
        index += 1;
    }
    out
}

fn push_heading(
    level: usize,
    heading_text: &str,
    width: usize,
    theme: &Theme,
    out: &mut Vec<RenderedLine>,
) {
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
    let mut count = 0usize;
    for (pos, (segment, join)) in wrap_with_joins(heading_text, width).into_iter().enumerate() {
        let source = if pos == 0 {
            format!("{} {segment}", "#".repeat(level))
        } else {
            segment.clone()
        };
        let mut rendered = render_inline_line(
            &InlineLineSpec {
                display_src: &segment,
                full_source: &source,
                prefix: "",
                base: style,
                gutter_cols: 0,
                join,
            },
            theme,
        );
        if level == 3 {
            uppercase_rendered_line(&mut rendered);
        }
        out.push(rendered);
        count += 1;
    }
    if level == 1 && count > 0 {
        out.push(RenderedLine::plain(
            Line::from(Span::styled(
                HAIRLINE.repeat(width),
                Style::default().fg(theme.border),
            )),
            String::new(),
            0,
            None,
        ));
    }
}

fn push_blockquote(quote_rest: &str, width: usize, theme: &Theme, out: &mut Vec<RenderedLine>) {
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
            &InlineLineSpec {
                display_src: &segment,
                full_source: &source,
                prefix: CONTENT_GUTTER,
                base: quote_style,
                gutter_cols: 2,
                join,
            },
            theme,
        ));
    }
}

fn push_list_item(
    indent: &str,
    marker: &str,
    body: &str,
    width: usize,
    theme: &Theme,
    out: &mut Vec<RenderedLine>,
) {
    let display_prefix = format!("{indent}{marker} ");
    let gutter = display_width(&display_prefix);
    let cont_prefix = " ".repeat(gutter);
    let base = Style::default().fg(theme.text);
    for (pos, (segment, join)) in wrap_with_joins(body, width.saturating_sub(gutter).max(8))
        .into_iter()
        .enumerate()
    {
        let (prefix, source) = if pos == 0 {
            (
                display_prefix.as_str(),
                format!("{indent}{marker} {segment}"),
            )
        } else {
            (cont_prefix.as_str(), segment.clone())
        };
        out.push(render_inline_line(
            &InlineLineSpec {
                display_src: &segment,
                full_source: &source,
                prefix,
                base,
                gutter_cols: gutter,
                join,
            },
            theme,
        ));
    }
}

fn parse_heading(trimmed: &str) -> Option<(usize, &str)> {
    let hashes = trimmed.bytes().take_while(|byte| *byte == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = trimmed.get(hashes..)?.strip_prefix(' ')?;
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
    let indent = raw.get(..indent_bytes)?;
    let rest = raw.get(indent_bytes..)?;
    for marker in ["-", "*", "+"] {
        if let Some(body) = rest.strip_prefix(marker).and_then(|s| s.strip_prefix(' ')) {
            return Some((indent, marker, body));
        }
    }
    let digits = rest
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if (1..=4).contains(&digits)
        && let Some(body) = rest.get(digits..).and_then(|s| s.strip_prefix(". "))
    {
        return Some((indent, rest.get(..digits + 1)?, body));
    }
    None
}

pub(super) fn render_inline_line(spec: &InlineLineSpec<'_>, theme: &Theme) -> RenderedLine {
    let mut spans = Vec::new();
    let mut col_map = Vec::new();
    if !spec.prefix.is_empty() {
        let color = if spec.prefix == CONTENT_GUTTER {
            theme.text_faint
        } else {
            theme.accent
        };
        spans.push(Span::styled(
            spec.prefix.to_owned(),
            Style::default().fg(color),
        ));
        col_map.resize(spec.gutter_cols, (0, 0));
    }
    let source_offset = spec
        .full_source
        .len()
        .saturating_sub(spec.display_src.len());
    let mut pos = 0usize;
    while let Some(tail) = spec.display_src.get(pos..)
        && !tail.is_empty()
    {
        if let Some(advance) = try_render_inline_token(
            tail,
            source_offset + pos,
            spec.base,
            theme,
            &mut spans,
            &mut col_map,
        ) {
            pos += advance;
            continue;
        }
        let char_len = tail.chars().next().map_or(1, char::len_utf8);
        let next_special = find_next_special(spec.display_src, pos + char_len);
        let chunk = spec.display_src.get(pos..next_special).unwrap_or(tail);
        push_mapped_span(
            &mut spans,
            &mut col_map,
            chunk,
            spec.base,
            source_offset + pos,
        );
        pos = next_special;
    }
    RenderedLine::mapped(
        Line::from(spans),
        spec.full_source.to_owned(),
        spec.gutter_cols,
        spec.join,
        col_map,
    )
}

fn try_render_inline_token(
    tail: &str,
    src_pos: usize,
    base: Style,
    theme: &Theme,
    spans: &mut Vec<Span<'static>>,
    col_map: &mut Vec<(usize, usize)>,
) -> Option<usize> {
    if let Some(after) = tail.strip_prefix('`')
        && let Some(end) = after.find('`')
    {
        let style = Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD);
        push_mapped_span(spans, col_map, after.get(..end)?, style, src_pos + 1);
        return Some(end + 2);
    }
    if let Some(after) = tail.strip_prefix("**")
        && let Some(end) = after.find("**")
        && end > 0
    {
        let style = base.add_modifier(Modifier::BOLD);
        push_mapped_span(spans, col_map, after.get(..end)?, style, src_pos + 2);
        return Some(end + 4);
    }
    if let Some(after) = tail.strip_prefix('*')
        && !after.starts_with('*')
        && let Some(end) = after.find('*')
        && end > 0
    {
        let style = base.add_modifier(Modifier::ITALIC);
        push_mapped_span(spans, col_map, after.get(..end)?, style, src_pos + 1);
        return Some(end + 2);
    }
    if let Some(after) = tail.strip_prefix('[')
        && let Some(close_bracket) = after.find("](")
        && let Some(url_tail) = after.get(close_bracket + 2..)
        && let Some(close_paren) = url_tail.find(')')
    {
        let label = after.get(..close_bracket)?;
        let url = url_tail.get(..close_paren)?;
        let style = Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::UNDERLINED);
        push_mapped_span(spans, col_map, label, style, src_pos + 1);
        let url_src = src_pos + close_bracket + 3;
        col_map.extend([(url_src, url_src), (url_src, url_src)]);
        extend_source_map(col_map, url, url_src);
        let url_end = url_src + url.len();
        col_map.push((url_end, url_end));
        let url_text = format!(" ({})", url.replace('\t', "    "));
        spans.push(Span::styled(
            url_text,
            Style::default().fg(theme.text_faint),
        ));
        return Some(close_bracket + 3 + close_paren + 1);
    }
    None
}

fn uppercase_rendered_line(rendered: &mut RenderedLine) {
    let mut new_map = Vec::with_capacity(rendered.col_to_source_range.len());
    let mut cursor = 0usize;
    let mut new_spans = Vec::with_capacity(rendered.line.spans.len());
    for span in &rendered.line.spans {
        let mut upper = String::new();
        for grapheme in span.content.graphemes(true) {
            let width = grapheme_display_width(grapheme);
            let uppercase = grapheme.to_uppercase();
            if width > 0 {
                let range = rendered
                    .col_to_source_range
                    .get(cursor)
                    .copied()
                    .unwrap_or((0, 0));
                new_map.extend(std::iter::repeat_n(range, display_width(&uppercase)));
                cursor += width;
            }
            upper.push_str(&uppercase);
        }
        new_spans.push(Span::styled(upper, span.style));
    }
    rendered.line = Line::from(new_spans);
    rendered.col_to_source_range = new_map;
}

fn find_next_special(text: &str, start: usize) -> usize {
    let Some(slice) = text.get(start..) else {
        return text.len();
    };
    for (rel, ch) in slice.char_indices() {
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
    extend_source_map(col_map, content, source_start);
    spans.push(Span::styled(expanded, style));
}
