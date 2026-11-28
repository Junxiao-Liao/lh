use ratatui::{
    style::Style,
    text::{Line, Span},
};
use rust_i18n::t;

use super::{overlay::BtwOverlay, strings};
use crate::{theme::Theme, transcript::wrap_line};

pub fn render(overlay: &BtwOverlay, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let inner = width.max(12);
    let mut lines = vec![
        Line::from(Span::styled(
            "[ephemeral · not sent to session history]",
            Style::default().fg(theme.text_faint),
        )),
        Line::default(),
    ];
    for wrapped in wrap_line(&overlay.question, inner) {
        lines.push(Line::from(Span::styled(
            wrapped,
            Style::default().fg(theme.text_strong),
        )));
    }
    lines.push(Line::default());
    if overlay.pending {
        lines.push(Line::from(Span::styled(
            t!(strings::PENDING).to_string(),
            Style::default().fg(theme.text_muted),
        )));
    }
    if let Some(error) = &overlay.error {
        for wrapped in wrap_line(&t!(strings::FAILED, detail = error.as_str()), inner) {
            lines.push(Line::from(Span::styled(
                wrapped,
                Style::default().fg(theme.error),
            )));
        }
    }
    for line in overlay.answer.lines() {
        for wrapped in wrap_line(line, inner) {
            lines.push(Line::from(Span::styled(
                wrapped,
                Style::default().fg(theme.text),
            )));
        }
    }
    lines
}
