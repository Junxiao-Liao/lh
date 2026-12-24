use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::rendered_line::RenderedLine;
use crate::{
    theme::Theme,
    ui::{
        glyphs::{CONTENT_GUTTER, HAIRLINE},
        text::{display_width, wrap_line, wrap_with_joins},
    },
};

pub(super) fn push_code_fence(
    raw_lines: &[&str],
    start: usize,
    lang: &str,
    width: usize,
    theme: &Theme,
    out: &mut Vec<RenderedLine>,
) -> usize {
    let raw = raw_lines.get(start).copied().unwrap_or("");
    out.extend(render_code_fence_top(raw, lang, width, theme));
    let mut index = start + 1;
    while let Some(&code_line) = raw_lines.get(index) {
        if code_line.trim_start().starts_with("```") {
            out.push(render_code_fence_bottom(code_line, width, theme));
            return index + 1;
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
    index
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
