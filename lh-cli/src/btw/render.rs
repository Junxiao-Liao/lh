//! Rendering for the side-question overlay: the question, the streaming or
//! finished answer, and a close hint. Display only; nothing here is recorded.

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{overlay::BtwOverlay, strings};
use crate::theme::Theme;

pub fn render(overlay: &BtwOverlay, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(Span::styled(
            t!(strings::TITLE).to_string(),
            Style::default().fg(theme.accent).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            overlay.question.clone(),
            Style::default().fg(theme.text_strong),
        )),
        Line::from(""),
    ];
    if overlay.pending {
        lines.push(Line::from(Span::styled(
            t!(strings::PENDING).to_string(),
            Style::default().fg(theme.text_muted),
        )));
    }
    if overlay.cancelled {
        lines.push(Line::from(Span::styled(
            t!(strings::CANCELLED).to_string(),
            Style::default().fg(theme.text_muted),
        )));
    }
    if let Some(error) = &overlay.error {
        lines.push(Line::from(Span::styled(
            t!(strings::FAILED, detail = error.as_str()).to_string(),
            Style::default().fg(theme.error),
        )));
    }
    for line in overlay.answer.lines() {
        lines.push(Line::from(Span::styled(
            line.to_owned(),
            Style::default().fg(theme.text),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        t!(strings::HINT).to_string(),
        Style::default().fg(theme.text_faint),
    )));
    let inner = width.saturating_sub(2).max(10);
    let wrapped: Vec<Line<'static>> = lines
        .into_iter()
        .flat_map(|line| wrap_line(line, inner))
        .skip(overlay.scroll)
        .collect();
    wrapped
}

fn wrap_line(line: Line<'static>, width: usize) -> Vec<Line<'static>> {
    let text: String = line.spans.iter().map(|span| span.content.as_ref()).collect();
    if text.chars().count() <= width {
        return vec![line];
    }
    let style = line.spans.first().map(|span| span.style).unwrap_or_default();
    let mut chunks = Vec::new();
    let mut current = String::new();
    for character in text.chars() {
        current.push(character);
        if current.chars().count() == width {
            chunks.push(Line::from(Span::styled(std::mem::take(&mut current), style)));
        }
    }
    if !current.is_empty() {
        chunks.push(Line::from(Span::styled(current, style)));
    }
    chunks
}