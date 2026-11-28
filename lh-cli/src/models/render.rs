use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{render::selection_lines, theme::Theme};

use super::{effort::EffortPicker, picker::ModelPicker};

pub fn render_model_picker(picker: &ModelPicker, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(Span::styled(
            t!("models.title", provider = picker.provider_id.as_str()).to_string(),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            format!("search: {}_", picker.selection.filter()),
            Style::default().fg(theme.text_strong),
        )),
    ];
    if !picker.has_query() {
        lines.push(Line::from(Span::styled(
            t!("models.search_hint", count = picker.models.len()).to_string(),
            Style::default().fg(theme.text_muted),
        )));
        return lines;
    }
    if picker.selection.is_empty() {
        lines.push(Line::from(Span::styled(
            t!("models.no_matches", query = picker.selection.filter()).to_string(),
            Style::default().fg(theme.warning),
        )));
        return lines;
    }
    lines.extend(selection_lines(&picker.selection, theme));
    lines
}

pub fn render_effort_picker(picker: &EffortPicker, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(Span::styled(
            t!("models.effort_title").to_string(),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            t!("models.effort_hint").to_string(),
            Style::default().fg(theme.text_muted),
        )),
    ];
    lines.extend(selection_lines(&picker.selection, theme));
    lines
}
