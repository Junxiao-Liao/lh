use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::{theme::Theme, transcript::display_width, ui::glyphs::EMPTY_GUTTER};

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
