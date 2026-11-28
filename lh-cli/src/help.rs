use ratatui::{
    style::Style,
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    commands,
    keymap::{Action, Keymap},
    theme::Theme,
    ui::{KeyHint, KvRow, glyphs::WARN, render_kv_row, render_section_header},
};

pub fn action_hints() -> Vec<KeyHint<'static>> {
    vec![KeyHint {
        key: "esc",
        label: "close",
    }]
}

pub fn render(keymap: &Keymap, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let width = width.max(24);
    let mut lines = Vec::new();

    lines.push(render_section_header(&t!("help.commands"), theme));
    let cmd_col = commands::registry()
        .iter()
        .map(|cmd| cmd.display_label().len())
        .max()
        .unwrap_or(16)
        .saturating_add(2)
        .min(22);

    for command in commands::registry() {
        let label = command.display_label();
        let description = t!(command.description_key);
        lines.push(render_kv_row(
            &KvRow {
                label: &label,
                value: description.as_ref(),
                meta: "",
                inherited: false,
                focused: false,
                muted_value: false,
                prefix: None,
            },
            cmd_col,
            width,
            theme,
        ));
    }

    lines.push(Line::default());
    lines.push(render_section_header(&t!("help.keybindings"), theme));

    let binding_rows: Vec<(String, &'static str, bool)> = Action::ALL
        .iter()
        .map(|action| {
            let bindings = keymap.bindings_for(*action);
            if *action == Action::ToggleHelp {
                let extra: Vec<String> = bindings.into_iter().filter(|b| b != "f1").collect();
                let label = if extra.is_empty() {
                    "? / /help".to_owned()
                } else {
                    format!("? / /help, {}", extra.join(", "))
                };
                (label, action.label(), false)
            } else if bindings.is_empty() {
                (t!("help.unbound").to_string(), action.label(), true)
            } else {
                (bindings.join(", "), action.label(), false)
            }
        })
        .collect();

    let key_col = binding_rows
        .iter()
        .map(|(keys, _, _)| keys.len())
        .max()
        .unwrap_or(16)
        .saturating_add(2)
        .min(22);

    for (binding_text, action_label, unbound) in &binding_rows {
        lines.push(render_kv_row(
            &KvRow {
                label: binding_text,
                value: action_label,
                meta: "",
                inherited: false,
                focused: false,
                muted_value: *unbound,
                prefix: None,
            },
            key_col,
            width,
            theme,
        ));
    }

    let diagnostics = keymap.diagnostics();
    if !diagnostics.is_empty() {
        lines.push(Line::default());
        lines.push(render_section_header("keymap warnings", theme));
        for diagnostic in diagnostics {
            for wrapped in crate::transcript::wrap_line(diagnostic, width.saturating_sub(4).max(16))
            {
                lines.push(Line::from(vec![
                    Span::styled(format!("  {WARN} "), Style::default().fg(theme.warning)),
                    Span::styled(wrapped, Style::default().fg(theme.warning)),
                ]));
            }
        }
    }

    lines
}
