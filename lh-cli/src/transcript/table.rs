use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::{
    theme::Theme,
    ui::{
        glyphs::HAIRLINE,
        text::{display_width, spans_display_width, wrap_spans},
    },
};

use super::{
    markdown::render_inline_line,
    rendered_line::{RenderedLine, extend_source_map},
};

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
    lines.get(index).is_some_and(|line| is_table_row(line))
        && lines
            .get(index + 1)
            .is_some_and(|next| is_table_separator(next))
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
            let nat = natural.get(col).copied().unwrap_or(0);
            if nat <= fair {
                if let Some(slot) = widths.get_mut(col) {
                    *slot = nat;
                }
                remaining = remaining.saturating_sub(nat);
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
        distribute_remaining_widths(natural, &pending, remaining, &mut widths);
    }

    widths
}

fn distribute_remaining_widths(
    natural: &[usize],
    pending: &[usize],
    remaining: usize,
    widths: &mut [usize],
) {
    let floor = (remaining / pending.len()).clamp(1, 8);
    let base_total = floor * pending.len();
    let leftover = remaining.saturating_sub(base_total);
    let excesses: Vec<usize> = pending
        .iter()
        .map(|&col| natural.get(col).copied().unwrap_or(0).saturating_sub(floor))
        .collect();
    let total_excess: usize = excesses.iter().sum();
    let mut used = 0usize;
    for (&col, &excess) in pending.iter().zip(excesses.iter()) {
        let extra = (excess * leftover).checked_div(total_excess).unwrap_or(0);
        let width = floor + extra;
        if let Some(slot) = widths.get_mut(col) {
            *slot = width;
        }
        used += width;
    }
    let mut remainder = remaining.saturating_sub(used);
    if remainder > 0 {
        let mut order: Vec<usize> = (0..pending.len()).collect();
        order.sort_by(|&a, &b| {
            let ea = excesses.get(a).copied().unwrap_or(0);
            let eb = excesses.get(b).copied().unwrap_or(0);
            let rem_a = (ea * leftover).checked_rem(total_excess).unwrap_or(0);
            let rem_b = (eb * leftover).checked_rem(total_excess).unwrap_or(0);
            rem_b.cmp(&rem_a).then_with(|| eb.cmp(&ea))
        });
        for idx in order {
            if remainder == 0 {
                break;
            }
            if let Some(&col) = pending.get(idx)
                && let Some(slot) = widths.get_mut(col)
            {
                *slot += 1;
                remainder -= 1;
            }
        }
    }
}

struct TableLayout<'a> {
    col_widths: &'a [usize],
    pad: usize,
    left_sep: &'static str,
    mid_sep: &'static str,
    right_sep: &'static str,
}

impl TableLayout<'_> {
    fn border(&self, left: &str, middle: &str, right: &str) -> String {
        let mut border = String::new();
        for (col, w) in self.col_widths.iter().enumerate() {
            border.push_str(if col == 0 { left } else { middle });
            border.push_str(&HAIRLINE.repeat(*w + self.pad));
        }
        border.push_str(right);
        border
    }
}

pub(super) fn render_table(rows: &[&str], width: usize, theme: &Theme) -> Vec<RenderedLine> {
    let parsed: Vec<Vec<String>> = rows.iter().map(|row| split_table_cells(row)).collect();
    let col_count = parsed.iter().map(Vec::len).max().unwrap_or(0);
    if col_count == 0 {
        return Vec::new();
    }
    let rendered_rows = render_table_cells(&parsed, col_count, theme);
    let mut natural = vec![1usize; col_count];
    for cells in rendered_rows.iter().flatten() {
        for (col, spans) in cells.iter().enumerate() {
            if let Some(slot) = natural.get_mut(col) {
                *slot = (*slot).max(spans_display_width(spans));
            }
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
    let layout = TableLayout {
        col_widths: &col_widths,
        pad,
        left_sep,
        mid_sep,
        right_sep,
    };

    let wrapped_rows: Vec<Option<Vec<Vec<Vec<Span<'static>>>>>> = rendered_rows
        .iter()
        .map(|row| {
            row.as_ref().map(|cells| {
                cells
                    .iter()
                    .enumerate()
                    .map(|(col, spans)| {
                        wrap_spans(spans, col_widths.get(col).copied().unwrap_or(1))
                    })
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
    let mut out = vec![RenderedLine::plain(
        Line::from(Span::styled(layout.border("╭", "┬", "╮"), border_style)),
        String::new(),
        0,
        None,
    )];
    for (row_idx, raw) in rows.iter().enumerate() {
        if row_idx == 1 {
            out.push(RenderedLine::plain(
                Line::from(Span::styled(layout.border("├", "┼", "┤"), border_style)),
                (*raw).to_owned(),
                0,
                None,
            ));
            continue;
        }
        if row_idx > 2 && has_wrapped_body_row {
            out.push(RenderedLine::plain(
                Line::from(Span::styled(
                    layout.border("├", "┼", "┤"),
                    Style::default().fg(theme.text_faint),
                )),
                String::new(),
                0,
                Some(""),
            ));
        }
        let Some(cells) = wrapped_rows.get(row_idx).and_then(Option::as_ref) else {
            continue;
        };
        push_wrapped_table_row(&mut out, cells, &layout, border_style);
    }
    out.push(RenderedLine::plain(
        Line::from(Span::styled(layout.border("╰", "┴", "╯"), border_style)),
        String::new(),
        0,
        None,
    ));
    out
}

fn render_table_cells(
    parsed: &[Vec<String>],
    col_count: usize,
    theme: &Theme,
) -> Vec<Option<Vec<Vec<Span<'static>>>>> {
    parsed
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
                    let cell = cells.get(col).map_or("", String::as_str);
                    render_inline_line(
                        &super::markdown::InlineLineSpec {
                            display_src: cell,
                            full_source: cell,
                            prefix: "",
                            base: cell_style,
                            gutter_cols: 0,
                            join: None,
                        },
                        theme,
                    )
                    .line
                    .spans
                })
                .collect();
            Some(rendered_cells)
        })
        .collect()
}

fn push_wrapped_table_row(
    out: &mut Vec<RenderedLine>,
    cells: &[Vec<Vec<Span<'static>>>],
    layout: &TableLayout<'_>,
    border_style: Style,
) {
    let row_height = cells.iter().map(Vec::len).max().unwrap_or(1);
    for sub_line in 0..row_height {
        let mut spans = Vec::new();
        let mut source = String::new();
        let mut col_map = Vec::new();
        let sep_width = display_width(layout.left_sep);
        for _ in 0..sep_width {
            col_map.push((0, 0));
        }
        spans.push(Span::styled(layout.left_sep, border_style));
        for (col, &w) in layout.col_widths.iter().enumerate() {
            if col > 0 {
                let tab_byte = source.len();
                for _ in 0..display_width(layout.mid_sep) {
                    col_map.push((tab_byte, tab_byte));
                }
                spans.push(Span::styled(layout.mid_sep, border_style));
                source.push('\t');
            }
            let cell_spans = cells
                .get(col)
                .and_then(|lines| lines.get(sub_line))
                .map_or(&[][..], Vec::as_slice);
            let used = spans_display_width(cell_spans);
            for cell_span in cell_spans {
                let base = source.len();
                extend_source_map(&mut col_map, cell_span.content.as_ref(), base);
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
        for _ in 0..display_width(layout.right_sep) {
            col_map.push((end_byte, end_byte));
        }
        spans.push(Span::styled(layout.right_sep, border_style));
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
