use ratatui::{
    style::{Modifier, Style},
    text::Span,
};

use super::text::spans_display_width;
use crate::theme::{RowFocus, Theme};

pub fn filled_style(theme: &Theme) -> Style {
    Style::default()
        .fg(theme.pill_active_bg)
        .bg(theme.pill_active_fg)
        .add_modifier(Modifier::BOLD | Modifier::REVERSED)
}

pub fn fill_focused_row(
    spans: Vec<Span<'static>>,
    width: usize,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let padding = " ".repeat(width.saturating_sub(spans_display_width(&spans)));
    spans
        .into_iter()
        .chain((!padding.is_empty()).then(|| Span::raw(padding)))
        .map(|span| {
            let style = focused_span_style(span.style, theme.row_focus);
            span.style(style)
        })
        .collect()
}

fn focused_span_style(style: Style, row_focus: RowFocus) -> Style {
    let stands_out = style.add_modifier.contains(Modifier::REVERSED);
    match row_focus {
        RowFocus::Hidden => style,
        RowFocus::Filled(_) if stands_out => style,
        RowFocus::Filled(color) => style.bg(color),
        RowFocus::Reversed if stands_out => Style::default().add_modifier(Modifier::BOLD),
        RowFocus::Reversed => {
            Style::default().add_modifier(style.add_modifier | Modifier::REVERSED)
        }
    }
}
