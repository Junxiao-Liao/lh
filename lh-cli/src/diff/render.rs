use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::parse::{Diff, DiffLine, LineKind};
use crate::{
    theme::Theme,
    ui::{
        KeyHint, PanelTone, box_lines, display_width,
        glyphs::{
            BOX_BOTTOM_LEFT, BOX_BOTTOM_RIGHT, BOX_TOP_LEFT, BOX_TOP_RIGHT, BOX_VERTICAL, HAIRLINE,
        },
        spans_display_width, wrap_line, wrap_spans,
    },
};

pub fn action_hints() -> Vec<KeyHint<'static>> {
    vec![
        KeyHint {
            key: "↑↓",
            label: "scroll",
        },
        KeyHint {
            key: "esc",
            label: "close",
        },
    ]
}

pub fn render(diff: &Diff, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let width = width.max(1);
    let inner_width = width.saturating_sub(4).max(1);
    let mut lines = Vec::new();
    for file in &diff.files {
        let additions = file
            .hunks
            .iter()
            .flat_map(|hunk| hunk.lines.iter())
            .filter(|line| line.kind == LineKind::Add)
            .count();
        let removals = file
            .hunks
            .iter()
            .flat_map(|hunk| hunk.lines.iter())
            .filter(|line| line.kind == LineKind::Remove)
            .count();
        let mut body = Vec::new();
        for hunk in &file.hunks {
            body.extend(render_hunk_header(&hunk.header, inner_width, theme));
            let mut numbers = parse_hunk_header(&hunk.header);
            let mut index = 0;
            while index < hunk.lines.len() {
                let line = &hunk.lines[index];
                let is_marker = line.text.starts_with("\\ No newline");
                let (old_number, new_number) = if is_marker || numbers.is_none() {
                    (None, None)
                } else {
                    let current = numbers.unwrap_or((0, 0));
                    match line.kind {
                        LineKind::Context => (Some(current.0), Some(current.1)),
                        LineKind::Remove => (Some(current.0), None),
                        LineKind::Add => (None, Some(current.1)),
                    }
                };
                if !is_marker && let Some((old, new)) = numbers.as_mut() {
                    match line.kind {
                        LineKind::Context => {
                            *old = old.saturating_add(1);
                            *new = new.saturating_add(1);
                        }
                        LineKind::Remove => *old = old.saturating_add(1),
                        LineKind::Add => *new = new.saturating_add(1),
                    }
                }
                let paired = next_is_pair(&hunk.lines, index);
                if paired {
                    let next = &hunk.lines[index + 1];
                    let (old_span, new_span) = changed_spans(&line.text, &next.text);
                    body.extend(render_line(
                        line,
                        Some(old_span),
                        old_number,
                        new_number,
                        inner_width,
                        theme,
                    ));
                    let next_numbers = if numbers.is_none() {
                        (None, None)
                    } else {
                        let current = numbers.unwrap_or((0, 0));
                        match next.kind {
                            LineKind::Context => (Some(current.0), Some(current.1)),
                            LineKind::Remove => (Some(current.0), None),
                            LineKind::Add => (None, Some(current.1)),
                        }
                    };
                    if let Some((old, new)) = numbers.as_mut() {
                        match next.kind {
                            LineKind::Context => {
                                *old = old.saturating_add(1);
                                *new = new.saturating_add(1);
                            }
                            LineKind::Remove => *old = old.saturating_add(1),
                            LineKind::Add => *new = new.saturating_add(1),
                        }
                    }
                    body.extend(render_line(
                        next,
                        Some(new_span),
                        next_numbers.0,
                        next_numbers.1,
                        inner_width,
                        theme,
                    ));
                    index += 2;
                } else {
                    body.extend(render_line(
                        line,
                        None,
                        old_number,
                        new_number,
                        inner_width,
                        theme,
                    ));
                    index += 1;
                }
            }
        }
        lines.extend(file_box_lines(
            &file.path,
            additions,
            removals,
            body,
            width,
            theme,
        ));
        lines.push(Line::default());
    }
    lines
}

fn file_box_lines(
    path: &str,
    additions: usize,
    removals: usize,
    body: Vec<Line<'static>>,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    if width < 16 {
        let stats = format!("+{additions} -{removals}");
        let inner = width.saturating_sub(4).max(1);
        let mut full_body: Vec<Line<'static>> = wrap_line(path, inner)
            .into_iter()
            .map(|segment| {
                Line::from(Span::styled(
                    segment,
                    Style::default()
                        .fg(theme.title)
                        .add_modifier(Modifier::BOLD),
                ))
            })
            .collect();
        full_body.extend(body);
        return box_lines(
            None,
            Some(&stats),
            full_body,
            width,
            false,
            PanelTone::Default,
            theme,
        );
    }
    let border_style = Style::default().fg(theme.border);
    let add_text = format!("+{additions}");
    let remove_text = format!("-{removals}");
    let add_width = display_width(&add_text);
    let remove_width = display_width(&remove_text);
    let content_width = width.saturating_sub(4);
    let title_budget = width.saturating_sub(add_width + remove_width + 9);
    let path_width = display_width(path);
    let mut full_body = Vec::new();
    let top = if path_width <= title_budget {
        let filler_width = width.saturating_sub(path_width + add_width + remove_width + 8);
        Line::from(vec![
            Span::styled(BOX_TOP_LEFT, border_style),
            Span::styled(format!("{HAIRLINE} "), border_style),
            Span::styled(
                path.to_owned(),
                Style::default()
                    .fg(theme.title)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(HAIRLINE.repeat(filler_width), border_style),
            Span::styled(
                add_text,
                Style::default()
                    .fg(theme.diff_add)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(
                remove_text,
                Style::default()
                    .fg(theme.diff_remove)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!(" {HAIRLINE}"), border_style),
            Span::styled(BOX_TOP_RIGHT, border_style),
        ])
    } else {
        for segment in wrap_line(path, content_width.max(1)) {
            full_body.push(Line::from(Span::styled(
                segment,
                Style::default()
                    .fg(theme.title)
                    .add_modifier(Modifier::BOLD),
            )));
        }
        full_body.push(Line::from(Span::styled(
            HAIRLINE.repeat(content_width),
            border_style,
        )));
        let filler_width = width.saturating_sub(add_width + remove_width + 7);
        Line::from(vec![
            Span::styled(BOX_TOP_LEFT, border_style),
            Span::styled(HAIRLINE.repeat(filler_width), border_style),
            Span::raw(" "),
            Span::styled(
                add_text,
                Style::default()
                    .fg(theme.diff_add)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(
                remove_text,
                Style::default()
                    .fg(theme.diff_remove)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!(" {HAIRLINE}"), border_style),
            Span::styled(BOX_TOP_RIGHT, border_style),
        ])
    };
    full_body.extend(body);
    let mut output = vec![top];
    for line in full_body {
        for wrapped in wrap_spans(&line.spans, content_width.max(1)) {
            let used = spans_display_width(&wrapped);
            let mut spans = vec![Span::styled(BOX_VERTICAL, border_style), Span::raw(" ")];
            spans.extend(wrapped);
            spans.push(Span::raw(" ".repeat(content_width.saturating_sub(used) + 1)));
            spans.push(Span::styled(BOX_VERTICAL, border_style));
            output.push(Line::from(spans));
        }
    }
    output.push(Line::from(vec![
        Span::styled(BOX_BOTTOM_LEFT, border_style),
        Span::styled(HAIRLINE.repeat(width.saturating_sub(2)), border_style),
        Span::styled(BOX_BOTTOM_RIGHT, border_style),
    ]));
    output
}

fn parse_hunk_header(header: &str) -> Option<(u64, u64)> {
    let rest = header.strip_prefix("@@")?.trim_start();
    let end = rest.find("@@")?;
    let inner = rest[..end].trim();
    let mut parts = inner.split_whitespace();
    let old = parse_range(parts.next()?.strip_prefix('-')?)?;
    let new = parse_range(parts.next()?.strip_prefix('+')?)?;
    Some((old, new))
}

fn parse_range(text: &str) -> Option<u64> {
    let start = text.split(',').next()?;
    start.parse::<u64>().ok()
}

fn render_hunk_header(header: &str, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let header_style = Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD);
    let header_width = display_width(header);
    if header_width + 2 <= width {
        return vec![Line::from(vec![
            Span::styled(header.to_owned(), header_style),
            Span::raw(" "),
            Span::styled(
                HAIRLINE.repeat(width.saturating_sub(header_width + 1)),
                Style::default().fg(theme.border),
            ),
        ])];
    }
    wrap_line(header, width.max(1))
        .into_iter()
        .map(|segment| Line::from(Span::styled(segment, header_style)))
        .collect()
}

fn next_is_pair(lines: &[DiffLine], index: usize) -> bool {
    lines[index].kind == LineKind::Remove
        && lines
            .get(index + 1)
            .is_some_and(|next| next.kind == LineKind::Add)
}

fn render_line(
    line: &DiffLine,
    emphasis: Option<(usize, usize)>,
    old_number: Option<u64>,
    new_number: Option<u64>,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let (gutter, color) = match line.kind {
        LineKind::Add => ("+", theme.diff_add),
        LineKind::Remove => ("-", theme.diff_remove),
        LineKind::Context => (" ", theme.text_muted),
    };
    let old_text = old_number.map_or_else(|| "    ".to_owned(), |number| format!("{number:>4}"));
    let new_text = new_number.map_or_else(|| "    ".to_owned(), |number| format!("{number:>4}"));
    let prefix_width = 14usize;
    let code_width = width.saturating_sub(prefix_width).max(1);
    let bg = match line.kind {
        LineKind::Add => theme.diff_add_bg,
        LineKind::Remove => theme.diff_remove_bg,
        LineKind::Context => ratatui::style::Color::Reset,
    };
    let base = if bg == ratatui::style::Color::Reset {
        Style::default().fg(color)
    } else {
        Style::default().fg(color).bg(bg)
    };
    let characters: Vec<char> = line.text.chars().collect();
    let code_spans = match emphasis {
        Some((start, end)) if start < characters.len() => {
            let clamped_end = end.min(characters.len());
            if start < clamped_end {
                let before: String = characters[..start].iter().collect();
                let middle: String = characters[start..clamped_end].iter().collect();
                let after: String = characters[clamped_end..].iter().collect();
                let mut spans = Vec::new();
                if !before.is_empty() {
                    spans.push(Span::styled(before, base));
                }
                spans.push(Span::styled(
                    middle,
                    base.add_modifier(Modifier::BOLD)
                        .add_modifier(Modifier::UNDERLINED),
                ));
                if !after.is_empty() {
                    spans.push(Span::styled(after, base));
                }
                spans
            } else {
                vec![Span::styled(line.text.clone(), base)]
            }
        }
        _ => vec![Span::styled(line.text.clone(), base)],
    };

    wrap_spans(&code_spans, code_width)
        .into_iter()
        .enumerate()
        .map(|(index, segment_spans)| {
            let mut spans = if index == 0 {
                vec![
                    Span::styled(old_text.clone(), Style::default().fg(theme.text_faint)),
                    Span::raw(" "),
                    Span::styled(new_text.clone(), Style::default().fg(theme.text_faint)),
                    Span::styled(" │ ", Style::default().fg(theme.border)),
                    Span::styled(format!("{gutter} "), base),
                ]
            } else {
                vec![
                    Span::raw("         "),
                    Span::styled(" │ ", Style::default().fg(theme.border)),
                    Span::styled("  ", base),
                ]
            };
            spans.extend(segment_spans);
            Line::from(spans)
        })
        .collect()
}

fn changed_spans(old: &str, new: &str) -> ((usize, usize), (usize, usize)) {
    let old_chars: Vec<char> = old.chars().collect();
    let new_chars: Vec<char> = new.chars().collect();
    let mut prefix = 0;
    while prefix < old_chars.len()
        && prefix < new_chars.len()
        && old_chars[prefix] == new_chars[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old_chars.len() - prefix
        && suffix < new_chars.len() - prefix
        && old_chars[old_chars.len() - 1 - suffix] == new_chars[new_chars.len() - 1 - suffix]
    {
        suffix += 1;
    }
    (
        (prefix, old_chars.len() - suffix),
        (prefix, new_chars.len() - suffix),
    )
}
