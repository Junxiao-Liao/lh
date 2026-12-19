use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    commands,
    keymap::{Action, Keymap},
    theme::Theme,
    ui::{KeyHint, PanelTone, box_lines, glyphs::WARN, truncate_ellipsis},
};

pub fn action_hints() -> Vec<KeyHint<'static>> {
    vec![
        KeyHint {
            key: "↑↓",
            label: "scroll",
        },
        KeyHint {
            key: "esc",
            label: "close",
        },
    ]
}

pub struct RenderedHelp {
    pub lines: Vec<Line<'static>>,
    pub command_rows: Vec<(usize, String)>,
}

fn aligned_row(
    label: &str,
    value: &str,
    label_width: usize,
    width: usize,
    muted_label: bool,
    muted_value: bool,
    theme: &Theme,
) -> Line<'static> {
    let fitted_label = truncate_ellipsis(label, label_width);
    let padding = label_width.saturating_sub(crate::transcript::display_width(&fitted_label));
    let value_budget = width.saturating_sub(label_width + 5).max(1);
    Line::from(vec![
        Span::raw("  "),
        Span::styled(
            fitted_label,
            if muted_label {
                Style::default().fg(theme.text_faint)
            } else {
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD)
            },
        ),
        Span::raw(" ".repeat(padding + 2)),
        Span::styled(
            truncate_ellipsis(value, value_budget),
            Style::default().fg(if muted_value {
                theme.text_faint
            } else {
                theme.text
            }),
        ),
    ])
}

pub fn render(keymap: &Keymap, width: usize, theme: &Theme) -> RenderedHelp {
    let width = width.max(1);
    let inner_width = width.saturating_sub(4).max(1);
    let registry = commands::registry();
    let cmd_col = registry
        .iter()
        .map(|cmd| cmd.display_label().len())
        .max()
        .unwrap_or(16)
        .min(30);

    let mut command_rows = Vec::new();
    let mut command_lines = Vec::new();
    for command in registry {
        let label = command.display_label();
        let description = t!(command.description_key).to_string();
        command_lines.push(aligned_row(
            &label,
            &description,
            cmd_col,
            inner_width,
            false,
            false,
            theme,
        ));
        command_rows.push((command_lines.len(), command.name.to_owned()));
    }

    let mut lines = vec![
        Line::from(Span::styled(
            t!("help.status_note").to_string(),
            Style::default().fg(theme.text_muted),
        )),
        Line::default(),
    ];
    lines.extend(box_lines(
        Some(t!("help.commands").as_ref()),
        None,
        command_lines,
        width,
        false,
        PanelTone::Default,
        theme,
    ));
    let mut rows = Vec::new();
    rows.extend(
        command_rows
            .into_iter()
            .map(|(line, command)| (line + 2, command)),
    );
    lines.push(Line::default());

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
        .min(30);
    let key_lines = binding_rows
        .iter()
        .map(|(binding_text, action_label, unbound)| {
            aligned_row(
                binding_text,
                action_label,
                key_col,
                inner_width,
                *unbound,
                false,
                theme,
            )
        })
        .collect();
    lines.extend(box_lines(
        Some(t!("help.keybindings").as_ref()),
        None,
        key_lines,
        width,
        false,
        PanelTone::Default,
        theme,
    ));

    let diagnostics = keymap.diagnostics();
    if !diagnostics.is_empty() {
        lines.push(Line::default());
        let mut warning_lines = Vec::new();
        for diagnostic in diagnostics {
            for wrapped in
                crate::transcript::wrap_line(diagnostic, inner_width.saturating_sub(4).max(16))
            {
                warning_lines.push(Line::from(vec![
                    Span::styled(format!("{WARN} "), Style::default().fg(theme.warning)),
                    Span::styled(wrapped, Style::default().fg(theme.warning)),
                ]));
            }
        }
        lines.extend(box_lines(
            Some(t!("help.warnings").as_ref()),
            None,
            warning_lines,
            width,
            false,
            PanelTone::Warning,
            theme,
        ));
    }

    RenderedHelp {
        lines,
        command_rows: rows,
    }
}
