use ratatui::{
    style::{Modifier, Style},
    text::Span,
};

use crate::theme::Theme;

pub fn render_segmented(
    options: &[&str],
    selected: usize,
    focused: bool,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let selected_style = if focused {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD)
    };
    let unselected_style = Style::default().fg(theme.text_muted);

    for (index, option) in options.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw("  "));
        }
        if index == selected {
            spans.push(Span::styled(format!("[{option}]"), selected_style));
        } else {
            spans.push(Span::styled((*option).to_owned(), unselected_style));
        }
    }
    spans
}

pub fn render_chip_group(
    label: &str,
    options: &[&str],
    selected: usize,
    toggle_key: Option<&str>,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    if !label.is_empty() {
        spans.push(Span::styled(
            label.to_owned(),
            Style::default().fg(theme.text_muted),
        ));
        if !options.is_empty() {
            spans.push(Span::raw("  "));
        }
    }
    spans.extend(render_segmented(options, selected, true, theme));
    if let Some(key) = toggle_key.filter(|text| !text.is_empty()) {
        spans.push(Span::raw("   "));
        spans.push(Span::styled(
            key.to_owned(),
            Style::default().fg(theme.text_faint),
        ));
    }
    spans
}
