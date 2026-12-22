use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::{
    theme::Theme,
    ui::{
        glyphs::HAIRLINE,
        text::{char_display_width, display_width, spans_display_width, wrap_spans},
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

fn allocate_column_widths(natural: &[usize], avail: usize) -> Vec<usize> {
    let col_count = natural.len();
    if col_count == 0 {
        return Vec::new();
    }
    if natural.iter().sum::<usize>() <= avail {
        return natural.to_vec();
    }
    let avail = avail.max(col_count);
    let mut widths = vec![0usize; col_count];
    let mut remaining = avail;
    let mut pending: Vec<usize> = (0..col_count).collect();

    loop {
        if pending.is_empty() {
            break;
        }
        let fair = remaining / pending.len();
        let mut locked_any = false;
        pending.retain(|&col| {
            if natural[col] <= fair {
                widths[col] = natural[col];
                remaining = remaining.saturating_sub(natural[col]);
                locked_any = true;
                false
            } else {
                true
            }
        });
        if !locked_any {
            break;
        }
    }

    if !pending.is_empty() {
        let floor = (remaining / pending.len()).clamp(1, 8);
        let base_total = floor * pending.len();
        let leftover = remaining.saturating_sub(base_total);
        let excesses: Vec<usize> = pending
            .iter()
            .map(|&col| natural[col].saturating_sub(floor))
            .collect();
        let total_excess: usize = excesses.iter().sum();
        let mut used = 0usize;
        for (&col, &excess) in pending.iter().zip(excesses.iter()) {
            let extra = (excess * leftover).checked_div(total_excess).unwrap_or(0);
            widths[col] = floor + extra;
            used += widths[col];
        }
        let mut remainder = remaining.saturating_sub(used);
        if remainder > 0 {
            let mut order: Vec<usize> = (0..pending.len()).collect();
            order.sort_by(|&a, &b| {
                let rem_a = (excesses[a] * leftover)
                    .checked_rem(total_excess)
                    .unwrap_or(0);
                let rem_b = (excesses[b] * leftover)
                    .checked_rem(total_excess)
                    .unwrap_or(0);
                rem_b
                    .cmp(&rem_a)
                    .then_with(|| excesses[b].cmp(&excesses[a]))
            });
            for idx in order {
                if remainder == 0 {
                    break;
                }
                widths[pending[idx]] += 1;
                remainder -= 1;
            }
        }
    }

    widths
}

pub(super) fn render_table(rows: &[&str], width: usize, theme: &Theme) -> Vec<RenderedLine> {
    let parsed: Vec<Vec<String>> = rows.iter().map(|row| split_table_cells(row)).collect();
    let col_count = parsed.iter().map(Vec::len).max().unwrap_or(0);
    if col_count == 0 {
        return Vec::new();
    }

    let rendered_rows: Vec<Option<Vec<Vec<Span<'static>>>>> = parsed
        .iter()
        .enumerate()
        .map(|(row_idx, cells)| {
            if row_idx == 1 {
                return None;
            }
            let cell_style = if row_idx == 0 {
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text)
            };
            let rendered_cells = (0..col_count)
                .map(|col| {
                    let cell = cells.get(col).map(String::as_str).unwrap_or("");
                    render_inline_line(cell, cell, "", cell_style, 0, None, theme)
                        .line
                        .spans
                })
                .collect();
            Some(rendered_cells)
        })
        .collect();

    let mut natural = vec![1usize; col_count];
    for cells in rendered_rows.iter().flatten() {
        for (col, spans) in cells.iter().enumerate() {
            natural[col] = natural[col].max(spans_display_width(spans));
        }
    }

    let standard_borders = col_count * 3 + 1;
    let compact_borders = width < standard_borders + col_count;
    let (pad, left_sep, mid_sep, right_sep) = if compact_borders {
        (0usize, "│", "│", "│")
    } else {
        (2usize, "│ ", " │ ", " │")
    };
    let borders_total = if compact_borders {
        col_count + 1
    } else {
        standard_borders
    };
    let avail = width.saturating_sub(borders_total).max(col_count);
    let col_widths = allocate_column_widths(&natural, avail);

    let wrapped_rows: Vec<Option<Vec<Vec<Vec<Span<'static>>>>>> = rendered_rows
        .iter()
        .map(|row| {
            row.as_ref().map(|cells| {
                cells
                    .iter()
                    .enumerate()
                    .map(|(col, spans)| wrap_spans(spans, col_widths[col]))
                    .collect()
            })
        })
        .collect();

    let has_wrapped_body_row = wrapped_rows
        .iter()
        .enumerate()
        .filter(|(idx, _)| *idx >= 2)
        .filter_map(|(_, row)| row.as_ref())
        .any(|cells| cells.iter().any(|lines| lines.len() > 1));

    let border_style = Style::default().fg(theme.border);
    let border_for = |left: &str, middle: &str, right: &str| {
        let mut border = String::new();
        for (col, w) in col_widths.iter().enumerate() {
            border.push_str(if col == 0 { left } else { middle });
            border.push_str(&HAIRLINE.repeat(*w + pad));
        }
        border.push_str(right);
        border
    };

    let mut out = Vec::new();
    out.push(RenderedLine::plain(
        Line::from(Span::styled(border_for("╭", "┬", "╮"), border_style)),
        String::new(),
        0,
        None,
    ));

    for (row_idx, raw) in rows.iter().enumerate() {
        if row_idx == 1 {
            out.push(RenderedLine::plain(
                Line::from(Span::styled(border_for("├", "┼", "┤"), border_style)),
                (*raw).to_owned(),
                0,
                None,
            ));
            continue;
        }
        if row_idx > 2 && has_wrapped_body_row {
            out.push(RenderedLine::plain(
                Line::from(Span::styled(
                    border_for("├", "┼", "┤"),
                    Style::default().fg(theme.text_faint),
                )),
                String::new(),
                0,
                Some(""),
            ));
        }
        let Some(cells) = wrapped_rows[row_idx].as_ref() else {
            continue;
        };
        let row_height = cells.iter().map(Vec::len).max().unwrap_or(1);
        for sub_line in 0..row_height {
            let mut spans = Vec::new();
            let mut source = String::new();
            let mut col_map = Vec::new();
            let sep_width = display_width(left_sep);
            for _ in 0..sep_width {
                col_map.push((0, 0));
            }
            spans.push(Span::styled(left_sep, border_style));
            for (col, &w) in col_widths.iter().enumerate() {
                if col > 0 {
                    let sep = mid_sep;
                    let tab_byte = source.len();
                    for _ in 0..display_width(sep) {
                        col_map.push((tab_byte, tab_byte));
                    }
                    spans.push(Span::styled(sep, border_style));
                    source.push('\t');
                }
                let cell_spans = cells[col].get(sub_line).map(Vec::as_slice).unwrap_or(&[]);
                let used = spans_display_width(cell_spans);
                for cell_span in cell_spans {
                    let base = source.len();
                    for (byte_rel, ch) in cell_span.content.char_indices() {
                        let byte = base + byte_rel;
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
                    source.push_str(cell_span.content.as_ref());
                }
                spans.extend(cell_spans.iter().cloned());
                if used < w {
                    let pad_byte = source.len();
                    for _ in 0..(w - used) {
                        col_map.push((pad_byte, pad_byte));
                    }
                    spans.push(Span::raw(" ".repeat(w - used)));
                }
            }
            let end_byte = source.len();
            for _ in 0..display_width(right_sep) {
                col_map.push((end_byte, end_byte));
            }
            spans.push(Span::styled(right_sep, border_style));
            let join = if sub_line == 0 { None } else { Some("") };
            out.push(RenderedLine::mapped(
                Line::from(spans),
                source,
                0,
                join,
                col_map,
            ));
        }
    }

    out.push(RenderedLine::plain(
        Line::from(Span::styled(border_for("╰", "┴", "╯"), border_style)),
        String::new(),
        0,
        None,
    ));
    out
}
