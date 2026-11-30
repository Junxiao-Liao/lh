use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::parse::{Diff, DiffLine, LineKind};
use crate::{theme::Theme, ui::{
        KeyHint, PanelTone, box_lines, clip_line,
        glyphs::{BOX_BOTTOM_LEFT, BOX_BOTTOM_RIGHT, BOX_TOP_LEFT, BOX_TOP_RIGHT, BOX_VERTICAL, HAIRLINE},
    }};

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
            body.push(render_hunk_header(&hunk.header, inner_width, theme));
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
                    body.push(render_line(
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
                    body.push(render_line(
                        next,
                        Some(new_span),
                        next_numbers.0,
                        next_numbers.1,
                        inner_width,
                        theme,
                    ));
                    index += 2;
                } else {
                    body.push(render_line(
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
        return box_lines(
            Some(path),
            Some(&stats),
            body,
            width,
            false,
            PanelTone::Default,
            theme,
        );
    }
    let border_style = Style::default().fg(theme.border);
    let add_text = format!("+{additions}");
    let remove_text = format!("-{removals}");
    let add_width = unicode_width::UnicodeWidthStr::width(add_text.as_str());
    let remove_width = unicode_width::UnicodeWidthStr::width(remove_text.as_str());
    let title_budget = width.saturating_sub(add_width + remove_width + 9).max(1);
    let title = truncate(path, title_budget);
    let title_width = unicode_width::UnicodeWidthStr::width(title.as_str());
    let filler_width = width.saturating_sub(title_width + add_width + remove_width + 8);
    let top = Line::from(vec![
        Span::styled(BOX_TOP_LEFT, border_style),
        Span::styled(format!("{HAIRLINE} "), border_style),
        Span::styled(
            title,
            Style::default()
                .fg(theme.title)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(HAIRLINE.repeat(filler_width), border_style),
        Span::styled(add_text, Style::default().fg(theme.diff_add).add_modifier(Modifier::BOLD)),
        Span::raw(" "),
        Span::styled(remove_text, Style::default().fg(theme.diff_remove).add_modifier(Modifier::BOLD)),
        Span::styled(format!(" {HAIRLINE}"), border_style),
        Span::styled(BOX_TOP_RIGHT, border_style),
    ]);
    let content_width = width.saturating_sub(4);
    let mut output = vec![top];
    for line in body {
        let clipped = clip_line(&line, content_width);
        let used: usize = clipped
            .iter()
            .map(|span| unicode_width::UnicodeWidthStr::width(span.content.as_ref()))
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

fn render_hunk_header(header: &str, width: usize, theme: &Theme) -> Line<'static> {
    let text = truncate(header, width.saturating_sub(2));
    let used = unicode_width::UnicodeWidthStr::width(text.as_str());
    Line::from(vec![
        Span::styled(
            text,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            HAIRLINE.repeat(width.saturating_sub(used + 1)),
            Style::default().fg(theme.border),
        ),
    ])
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
) -> Line<'static> {
    let (gutter, color) = match line.kind {
        LineKind::Add => ("+", theme.diff_add),
        LineKind::Remove => ("-", theme.diff_remove),
        LineKind::Context => (" ", theme.text_muted),
    };
    let old_text = old_number.map_or_else(|| "    ".to_owned(), |number| format!("{number:>4}"));
    let new_text = new_number.map_or_else(|| "    ".to_owned(), |number| format!("{number:>4}"));
    let number_width = 14;
    let text = truncate(&line.text, width.saturating_sub(number_width + 3));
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
    let mut spans = vec![
        Span::styled(old_text, Style::default().fg(theme.text_faint)),
        Span::raw(" "),
        Span::styled(new_text, Style::default().fg(theme.text_faint)),
        Span::styled(" │ ", Style::default().fg(theme.border)),
        Span::styled(format!("{gutter} "), base),
    ];
    let characters: Vec<char> = text.chars().collect();
    match emphasis {
        Some((start, end)) if start < characters.len() => {
            let clamped_end = end.min(characters.len());
            if start < clamped_end {
                let before: String = characters[..start].iter().collect();
                let middle: String = characters[start..clamped_end].iter().collect();
                let after: String = characters[clamped_end..].iter().collect();
                spans.push(Span::styled(before, base));
                spans.push(Span::styled(
                    middle,
                    base.add_modifier(Modifier::BOLD)
                        .add_modifier(Modifier::UNDERLINED),
                ));
                spans.push(Span::styled(after, base));
            } else {
                spans.push(Span::styled(text, base));
            }
        }
        _ => spans.push(Span::styled(text, base)),
    }
    Line::from(spans)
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

fn truncate(text: &str, width: usize) -> String {
    if unicode_width::UnicodeWidthStr::width(text) <= width {
        return text.to_owned();
    }
    let mut result = String::new();
    let mut used = 0;
    for character in text.chars() {
        let char_width = unicode_width::UnicodeWidthChar::width(character).unwrap_or(0);
        if used + char_width > width.saturating_sub(1) {
            break;
        }
        result.push(character);
        used += char_width;
    }
    result.push('…');
    result
}
