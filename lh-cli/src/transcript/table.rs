use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::{
    theme::Theme,
    ui::{
        glyphs::HAIRLINE,
        text::{char_display_width, display_width},
    },
};

use super::{markdown::render_inline_line, rendered_line::RenderedLine};

pub(super) fn is_table_row(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.contains('|') && trimmed.split('|').count() >= 3
}

pub(super) fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim().trim_matches('|');
    if trimmed.is_empty() {
        return false;
    }
    trimmed.split('|').all(|cell| {
        let c = cell.trim();
        !c.is_empty() && c.bytes().all(|b| matches!(b, b'-' | b':' | b' ')) && c.contains('-')
    })
}

pub(super) fn is_table_start(lines: &[&str], index: usize) -> bool {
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

pub(super) fn render_table(rows: &[&str], width: usize, theme: &Theme) -> Vec<RenderedLine> {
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
