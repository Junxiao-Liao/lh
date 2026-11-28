use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{overlay::BtwOverlay, strings};
use crate::{
    theme::Theme,
    transcript::wrap_line,
    ui::{
        Callout, CalloutTone, KeyHint,
        glyphs::{EMPTY_GUTTER, FOCUS_GUTTER},
        render_callout,
    },
};

pub fn action_hints() -> Vec<KeyHint<'static>> {
    vec![KeyHint {
        key: "esc",
        label: "close",
    }]
}

pub fn render(overlay: &BtwOverlay, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let inner = width.saturating_sub(2).max(12);
    let mut lines = Vec::new();
    lines.extend(render_callout(
        &Callout {
            tone: CalloutTone::Info,
            title: None,
            body: "Ephemeral side question (not sent to session history).",
        },
        width,
        theme,
    ));
    lines.push(Line::default());

    for (index, wrapped) in wrap_line(&overlay.question, inner).into_iter().enumerate() {
        let prefix = if index == 0 {
            FOCUS_GUTTER
        } else {
            EMPTY_GUTTER
        };
        lines.push(Line::from(vec![
            Span::styled(
                prefix,
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                wrapped,
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
    }
    lines.push(Line::default());
    if overlay.pending {
        lines.push(Line::from(Span::styled(
            format!("{EMPTY_GUTTER}{}", t!(strings::PENDING)),
            Style::default().fg(theme.text_muted),
        )));
    }
    if let Some(error) = &overlay.error {
        for wrapped in wrap_line(&t!(strings::FAILED, detail = error.as_str()), inner) {
            lines.push(Line::from(Span::styled(
                format!("{EMPTY_GUTTER}{wrapped}"),
                Style::default().fg(theme.error),
            )));
        }
    }
    for line in overlay.answer.lines() {
        for wrapped in wrap_line(line, inner) {
            lines.push(Line::from(Span::styled(
                format!("{EMPTY_GUTTER}{wrapped}"),
                Style::default().fg(theme.text),
            )));
        }
    }
    lines
}
