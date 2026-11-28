use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::parse::{Diff, DiffLine, LineKind};
use crate::{theme::Theme, ui::KeyHint};

pub fn action_hints() -> Vec<KeyHint<'static>> {
    vec![KeyHint {
        key: "esc",
        label: "close",
    }]
}

pub fn render(diff: &Diff, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for file in &diff.files {
        lines.push(Line::from(Span::styled(
            truncate(&file.path, width),
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        )));
        for hunk in &file.hunks {
            lines.push(Line::from(Span::styled(
                truncate(&hunk.header, width),
                Style::default().fg(theme.text_faint),
            )));
            let mut index = 0;
            while index < hunk.lines.len() {
                let line = &hunk.lines[index];
                let paired = next_is_pair(&hunk.lines, index);
                if paired {
                    let next = &hunk.lines[index + 1];
                    let (old_span, new_span) = changed_spans(&line.text, &next.text);
                    lines.push(render_line(line, Some(old_span), width, theme));
                    lines.push(render_line(next, Some(new_span), width, theme));
                    index += 2;
                } else {
                    lines.push(render_line(line, None, width, theme));
                    index += 1;
                }
            }
        }
        lines.push(Line::default());
    }
    lines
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
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let (gutter, color) = match line.kind {
        LineKind::Add => ("+", theme.diff_add),
        LineKind::Remove => ("-", theme.diff_remove),
        LineKind::Context => (" ", theme.text_muted),
    };
    let text = truncate(&line.text, width.saturating_sub(2));
    let base = Style::default().fg(color);
    let mut spans = vec![Span::styled(format!("{gutter} "), base)];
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
