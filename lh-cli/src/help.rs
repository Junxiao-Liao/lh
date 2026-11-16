//! The `/help` view: the gated command registry and the active keymap.

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    commands,
    keymap::{Action, Keymap, format},
    theme::Theme,
};

pub fn render(keymap: &Keymap, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    lines.push(header(t!("help.commands").to_string(), theme));
    for command in commands::registry() {
        let description = t!(command.description_key);
        lines.push(Line::from(vec![
            Span::styled(format!("/{}", command.name), Style::default().fg(theme.accent)),
            Span::styled(format!("  {description}"), Style::default().fg(theme.text)),
        ]));
    }
    lines.push(Line::default());
    lines.push(header(t!("help.keybindings").to_string(), theme));
    for action in Action::ALL {
        let binding = keymap
            .binding_for(*action)
            .map(format)
            .unwrap_or_else(|| t!("help.unbound").to_string());
        lines.push(Line::from(vec![
            Span::styled(format!("{binding}  "), Style::default().fg(theme.text_strong)),
            Span::styled(action.name(), Style::default().fg(theme.text_muted)),
        ]));
    }
    lines
}

fn header(text: String, theme: &Theme) -> Line<'static> {
    Line::from(Span::styled(
        text,
        Style::default().fg(theme.accent).add_modifier(Modifier::BOLD),
    ))
}