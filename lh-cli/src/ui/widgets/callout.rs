use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::ui::glyphs::{CALLOUT_BAR, EMPTY_GUTTER};
use crate::{theme::Theme, transcript::wrap_line};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalloutTone {
    Info,
    Warning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Callout<'a> {
    pub tone: CalloutTone,
    pub title: Option<&'a str>,
    pub body: &'a str,
}

pub fn render_callout(callout: &Callout<'_>, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let (bar_color, title_color) = match callout.tone {
        CalloutTone::Info => (theme.accent, theme.title),
        CalloutTone::Warning => (theme.warning, theme.warning),
    };
    let bar_style = Style::default()
        .fg(bar_color)
        .add_modifier(Modifier::BOLD);
    let wrap_width = width.saturating_sub(4).max(16);
    let mut lines = Vec::new();

    if let Some(title) = callout.title.filter(|text| !text.trim().is_empty()) {
        let title_style = Style::default()
            .fg(title_color)
            .add_modifier(Modifier::BOLD);
        for segment in wrap_line(title, wrap_width) {
            lines.push(callout_line(segment, bar_style, title_style));
        }
    }

    if !callout.body.trim().is_empty() {
        let body_style = Style::default()
            .fg(theme.text_muted)
            .add_modifier(Modifier::ITALIC);
        for segment in wrap_line(callout.body, wrap_width) {
            lines.push(callout_line(segment, bar_style, body_style));
        }
    }

    lines
}

fn callout_line(text: String, bar_style: Style, text_style: Style) -> Line<'static> {
    Line::from(vec![
        Span::styled(EMPTY_GUTTER, Style::default()),
        Span::styled(CALLOUT_BAR, bar_style),
        Span::styled(text, text_style),
    ])
}
