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

    let mut spans = Vec::new();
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
    spans.push(Span::styled(gutter, gutter_style));
    let mut used = display_width(gutter);

    let prefix_text = row.prefix.unwrap_or("");
    let prefix_width = display_width(prefix_text);
    if !prefix_text.is_empty() {
        spans.push(Span::styled(
            prefix_text.to_owned(),
            Style::default().fg(theme.text_faint),
        ));
        used += prefix_width;
    }

    let label_style = if row.focused {
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let right_limit = total_width.saturating_sub(1).max(1);
    let label_budget = right_limit.saturating_sub(used);
    let label_text = truncate_ellipsis(row.label, label_budget);
    let label_cols = display_width(&label_text);
    spans.push(Span::styled(label_text, label_style));
    used += label_cols;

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
        let aligned_pad = if used + 2 <= target_value_col {
            target_value_col - used
        } else {
            2
        };
        let value_width = display_width(&full_value);
        let meta_reserve = if meta_width > 0 { meta_width + 2 } else { 0 };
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

    if !full_value.is_empty() && used < right_limit {
        let reserved_for_meta = if meta_width > 0 && right_limit > used + meta_width + 6 {
            meta_width + 2
        } else {
            0
        };
        let value_budget = right_limit.saturating_sub(used + reserved_for_meta);
        if value_budget > 0 {
            let value_text = truncate_ellipsis(&full_value, value_budget);
            let value_cols = display_width(&value_text);
            let value_style = if row.warning {
                Style::default().fg(theme.warning)
            } else if row.inherited || row.muted_value {
                Style::default().fg(theme.text_faint)
            } else {
                Style::default().fg(theme.text)
            };
            spans.push(Span::styled(value_text, value_style));
            used += value_cols;
        }
    }

    if meta_width > 0 && used + 2 + meta_width <= right_limit {
        let gap = right_limit - used - meta_width;
        spans.push(Span::raw(" ".repeat(gap)));
        spans.push(Span::styled(
            row.meta.to_owned(),
            Style::default().fg(if row.warning {
                theme.warning
            } else {
                theme.text_faint
            }),
        ));
    }

    if row.focused && theme.row_focus_bg != Color::Reset {
        for span in &mut spans {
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

    Line::from(spans)
}
