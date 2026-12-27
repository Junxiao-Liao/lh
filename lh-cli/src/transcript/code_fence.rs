use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::rendered_line::RenderedLine;
use crate::{
    theme::Theme,
    ui::{
        glyphs::{CONTENT_GUTTER, CONTENT_GUTTER_RIGHT, HAIRLINE},
        text::{display_width, wrap_line, wrap_with_joins},
    },
};

const FENCE: &str = "```";

pub(super) fn is_code_fence(line: &str) -> bool {
    line.trim_start().starts_with(FENCE)
}

pub(super) fn push_code_fence(
    raw_lines: &[&str],
    start: usize,
    width: usize,
    theme: &Theme,
    out: &mut Vec<RenderedLine>,
) -> usize {
    let raw = raw_lines.get(start).copied().unwrap_or("");
    out.extend(render_code_fence_top(raw, width, theme));
    let mut index = start + 1;
    while let Some(&code_line) = raw_lines.get(index) {
        if is_code_fence(code_line) {
            out.push(render_code_fence_bottom(code_line, width, theme));
            return index + 1;
        }
        out.extend(render_code_lines(code_line, width, theme));
        index += 1;
    }
    out.push(render_code_fence_bottom("", width, theme));
    index
}

pub(super) fn render_code_lines(
    code_line: &str,
    width: usize,
    theme: &Theme,
) -> impl Iterator<Item = RenderedLine> {
    let style = Style::default()
        .fg(theme.text_strong)
        .bg(theme.surface_raised);
    wrap_with_joins(code_line, inner_width(width))
        .into_iter()
        .map(move |(segment, join)| {
            let line = boxed_line(segment.replace('\t', "    "), style, width, theme);
            RenderedLine::plain(line, segment, 2, join)
        })
}

fn inner_width(width: usize) -> usize {
    width.saturating_sub(4).max(1)
}

fn boxed_line(text: String, style: Style, width: usize, theme: &Theme) -> Line<'static> {
    let border = Style::default().fg(theme.text_faint);
    let padding = " ".repeat(inner_width(width).saturating_sub(display_width(&text)));
    Line::from(vec![
        Span::styled(CONTENT_GUTTER, border),
        Span::styled(text, style),
        Span::styled(padding, style),
        Span::styled(CONTENT_GUTTER_RIGHT, border),
    ])
}

pub(super) fn render_code_fence_top(raw: &str, width: usize, theme: &Theme) -> Vec<RenderedLine> {
    let lang = raw
        .trim_start()
        .strip_prefix(FENCE)
        .unwrap_or_default()
        .trim();
    let border = Style::default().fg(theme.border);
    let lang_style = Style::default()
        .fg(theme.accent_secondary)
        .bg(theme.surface_raised)
        .add_modifier(Modifier::BOLD);
    let tag = format!("─ {lang} ");
    let tag_fits = !lang.is_empty() && display_width(&tag) + 2 <= width;
    let tag_width = if tag_fits { display_width(&tag) } else { 0 };
    let mut spans = vec![Span::styled("╭", border)];
    if tag_fits {
        spans.push(Span::styled(tag, lang_style));
    }
    spans.push(Span::styled(
        format!("{}╮", HAIRLINE.repeat(width.saturating_sub(tag_width + 2))),
        border,
    ));
    let mut lines = vec![RenderedLine::plain(
        Line::from(spans),
        raw.to_owned(),
        0,
        None,
    )];
    if !lang.is_empty() && !tag_fits {
        lines.extend(
            wrap_line(lang, inner_width(width))
                .into_iter()
                .map(|segment| {
                    RenderedLine::plain(
                        boxed_line(segment, lang_style, width, theme),
                        String::new(),
                        2,
                        Some(""),
                    )
                }),
        );
    }
    lines
}

pub(super) fn render_code_fence_bottom(raw: &str, width: usize, theme: &Theme) -> RenderedLine {
    let label = format!("╰{}╯", HAIRLINE.repeat(width.saturating_sub(2)));
    let line = Line::from(Span::styled(label, Style::default().fg(theme.border)));
    RenderedLine::plain(line, raw.to_owned(), 0, None)
}
