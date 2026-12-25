use ratatui::{
    style::{Color, Modifier, Style},
    text::Line,
};
use rust_i18n::t;

use super::{overlay::BtwOverlay, strings};
use crate::{
    theme::Theme,
    transcript::{render_markdown, wrap_line},
    ui::glyphs::SPINNER_FRAMES,
};

pub fn btw_lines(
    overlay: &BtwOverlay,
    tick: u64,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let question = Style::default()
        .fg(theme.text_strong)
        .add_modifier(Modifier::BOLD);
    let mut lines = plain_lines(&overlay.question, question, width);
    lines.push(Line::default());
    lines.extend(
        render_markdown(&overlay.answer, width, theme)
            .into_iter()
            .map(|rendered| rendered.line),
    );
    if let Some(error) = &overlay.error {
        let failure = t!(strings::FAILED, detail = error.as_str());
        lines.extend(colored_lines(&failure, theme.error, width));
    } else if overlay.pending {
        let spinner = SPINNER_FRAMES.get(tick as usize / 2 % SPINNER_FRAMES.len());
        let progress = spinner.copied().unwrap_or_default();
        lines.push(Line::styled(progress, Style::default().fg(theme.accent)));
    } else if overlay.answer.trim().is_empty() {
        lines.extend(colored_lines(
            &t!(strings::WITHOUT_TEXT),
            theme.text_muted,
            width,
        ));
    }
    lines
}

fn colored_lines(text: &str, color: Color, width: usize) -> Vec<Line<'static>> {
    plain_lines(text, Style::default().fg(color), width)
}

fn plain_lines(text: &str, style: Style, width: usize) -> Vec<Line<'static>> {
    wrap_line(text, width)
        .into_iter()
        .map(|line| Line::styled(line, style))
        .collect()
}
