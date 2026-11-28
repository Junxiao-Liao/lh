use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    commands,
    keymap::{Action, Keymap},
    theme::Theme,
};

pub fn render(keymap: &Keymap, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    lines.push(header(t!("help.commands").to_string(), theme));
    let cmd_col = commands::registry()
        .iter()
        .map(|cmd| cmd.display_label().len())
        .max()
        .unwrap_or(16)
        .min(26);
    for command in commands::registry() {
        let label = command.display_label();
        let pad = cmd_col.saturating_sub(label.len()) + 2;
        let description = t!(command.description_key);
        lines.push(Line::from(vec![
            Span::styled(label, Style::default().fg(theme.accent)),
            Span::styled(" ".repeat(pad), Style::default()),
            Span::styled(description.to_string(), Style::default().fg(theme.text)),
        ]));
    }
    lines.push(Line::default());
    lines.push(header(t!("help.keybindings").to_string(), theme));
    for action in Action::ALL {
        let bindings = keymap.bindings_for(*action);
        let binding_text = if bindings.is_empty() {
            t!("help.unbound").to_string()
        } else {
            bindings.join(", ")
        };
        let key_col = 24usize;
        let pad = key_col.saturating_sub(binding_text.len()).max(2);
        lines.push(Line::from(vec![
            Span::styled(
                binding_text,
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" ".repeat(pad), Style::default()),
            Span::styled(action.label(), Style::default().fg(theme.text)),
        ]));
    }
    let diagnostics = keymap.diagnostics();
    if !diagnostics.is_empty() {
        lines.push(Line::default());
        lines.push(header("keymap warnings".to_owned(), theme));
        for diagnostic in diagnostics {
            for wrapped in crate::transcript::wrap_line(diagnostic, width.max(20)) {
                lines.push(Line::from(Span::styled(
                    wrapped,
                    Style::default().fg(theme.warning),
                )));
            }
        }
    }
    lines
}

fn header(text: String, theme: &Theme) -> Line<'static> {
    Line::from(Span::styled(
        text,
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    ))
}
