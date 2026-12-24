use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use crate::ui::{
    glyphs::{EMPTY_GUTTER, FOCUS_GUTTER, INHERIT},
    text::truncate_ellipsis,
};
use crate::{theme::Theme, transcript::display_width};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KvRow<'a> {
    pub label: &'a str,
    pub value: &'a str,
    pub meta: &'a str,
    pub inherited: bool,
    pub focused: bool,
    pub muted_value: bool,
    pub warning: bool,
    pub prefix: Option<&'a str>,
}

pub fn render_section_header(title: &str, theme: &Theme) -> Line<'static> {
    section_header(title, 2, theme)
}

pub fn render_section_header_wide(title: &str, width: usize, theme: &Theme) -> Line<'static> {
    section_header(title, width, theme)
}

fn section_header(title: &str, width: usize, theme: &Theme) -> Line<'static> {
    let prefix = format!("{EMPTY_GUTTER}── ");
    let suffix_width = width.saturating_sub(display_width(&prefix) + display_width(title) + 1);
    Line::from(vec![
        Span::raw(EMPTY_GUTTER),
        Span::styled("──", Style::default().fg(theme.border)),
        Span::raw(" "),
        Span::styled(
            title.to_owned(),
            Style::default()
                .fg(theme.title)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            "─".repeat(suffix_width.max(2)),
            Style::default().fg(theme.border),
        ),
    ])
}

pub fn render_kv_row(
    row: &KvRow<'_>,
    label_width: usize,
    total_width: usize,
    theme: &Theme,
) -> Line<'static> {
    if total_width == 0 {
        return Line::default();
    }
    let (gutter, gutter_style) = if row.focused {
        (
            FOCUS_GUTTER,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        (EMPTY_GUTTER, Style::default())
    };
    let mut spans = vec![Span::styled(gutter, gutter_style)];
    let mut used = display_width(gutter);
    let right_limit = total_width.saturating_sub(1).max(1);
    used += push_kv_label(&mut spans, row, right_limit.saturating_sub(used), theme);

    let full_value = if row.inherited && !row.value.is_empty() {
        format!("{INHERIT}{}", row.value)
    } else if row.inherited {
        INHERIT.trim_end().to_owned()
    } else {
        row.value.to_owned()
    };
    let meta_width = if row.meta.is_empty() {
        0
    } else {
        display_width(row.meta)
    };
    if !full_value.is_empty() || meta_width > 0 {
        let target_value_col = display_width(gutter) + label_width;
        let aligned_pad = target_value_col.saturating_sub(used).max(2);
        let meta_reserve = if meta_width > 0 { meta_width + 2 } else { 0 };
        let value_width = display_width(&full_value);
        let aligned_fits = used + aligned_pad + value_width + meta_reserve <= right_limit;
        let compact_fits = used + 2 + value_width + meta_reserve <= right_limit;
        let pad_after_label = if !aligned_fits && compact_fits {
            2
        } else {
            aligned_pad
        };
        if used + pad_after_label < right_limit {
            spans.push(Span::raw(" ".repeat(pad_after_label)));
            used += pad_after_label;
        }
    }
    used += push_kv_value(
        &mut spans,
        row,
        &full_value,
        meta_width,
        right_limit.saturating_sub(used),
        theme,
    );
    if meta_width > 0 && used + 2 + meta_width <= right_limit {
        spans.push(Span::raw(" ".repeat(right_limit - used - meta_width)));
        let color = if row.warning {
            theme.warning
        } else {
            theme.text_faint
        };
        spans.push(Span::styled(
            row.meta.to_owned(),
            Style::default().fg(color),
        ));
    }
    if row.focused && theme.row_focus_bg != Color::Reset {
        apply_kv_focus_bg(&mut spans, total_width, theme);
    }
    Line::from(spans)
}

fn push_kv_label(
    spans: &mut Vec<Span<'static>>,
    row: &KvRow<'_>,
    budget: usize,
    theme: &Theme,
) -> usize {
    let mut used = 0usize;
    let prefix_text = row.prefix.unwrap_or("");
    if !prefix_text.is_empty() {
        used += display_width(prefix_text);
        spans.push(Span::styled(
            prefix_text.to_owned(),
            Style::default().fg(theme.text_faint),
        ));
    }
    let label_style = if row.focused {
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let label_text = truncate_ellipsis(row.label, budget.saturating_sub(used));
    used += display_width(&label_text);
    spans.push(Span::styled(label_text, label_style));
    used
}

fn push_kv_value(
    spans: &mut Vec<Span<'static>>,
    row: &KvRow<'_>,
    full_value: &str,
    meta_width: usize,
    remaining: usize,
    theme: &Theme,
) -> usize {
    if full_value.is_empty() || remaining == 0 {
        return 0;
    }
    let reserved = if meta_width > 0 && remaining > meta_width + 6 {
        meta_width + 2
    } else {
        0
    };
    let budget = remaining.saturating_sub(reserved);
    if budget == 0 {
        return 0;
    }
    let value_text = truncate_ellipsis(full_value, budget);
    let cols = display_width(&value_text);
    let color = if row.warning {
        theme.warning
    } else if row.inherited || row.muted_value {
        theme.text_faint
    } else {
        theme.text
    };
    spans.push(Span::styled(value_text, Style::default().fg(color)));
    cols
}

fn apply_kv_focus_bg(spans: &mut Vec<Span<'static>>, total_width: usize, theme: &Theme) {
    for span in spans.iter_mut() {
        span.style = span.style.bg(theme.row_focus_bg);
    }
    let used: usize = spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();
    if used < total_width {
        spans.push(Span::styled(
            " ".repeat(total_width - used),
            Style::default().bg(theme.row_focus_bg),
        ));
    }
}
