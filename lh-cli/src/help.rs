use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    commands,
    theme::Theme,
    ui::{PanelTone, box_lines, display_width, wrap_line},
};

pub fn action_hints() -> Vec<(String, String)> {
    vec![
        ("↑↓".to_owned(), t!("help.hint_scroll").to_string()),
        ("esc".to_owned(), t!("help.hint_close").to_string()),
    ]
}

pub struct RenderedHelp {
    pub lines: Vec<Line<'static>>,
}

fn aligned_rows(
    label: &str,
    value: &str,
    label_width: usize,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let label_style = Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD);
    let value_style = Style::default().fg(theme.text);
    let label_cols = display_width(label);
    if label_cols > label_width || width <= label_width + 12 {
        let mut lines = Vec::new();
        for segment in wrap_line(label, width.saturating_sub(2).max(1)) {
            lines.push(Line::from(vec![
                Span::raw("  "),
                Span::styled(segment, label_style),
            ]));
        }
        for segment in wrap_line(value, width.saturating_sub(4).max(1)) {
            lines.push(Line::from(vec![
                Span::raw("    "),
                Span::styled(segment, value_style),
            ]));
        }
        return lines;
    }
    let padding = label_width.saturating_sub(label_cols);
    let indent = " ".repeat(label_width + 4);
    let value_budget = width.saturating_sub(label_width + 4).max(1);
    let wrapped = wrap_line(value, value_budget);
    wrapped
        .into_iter()
        .enumerate()
        .map(|(index, segment)| {
            if index == 0 {
                Line::from(vec![
                    Span::raw("  "),
                    Span::styled(label.to_owned(), label_style),
                    Span::raw(" ".repeat(padding + 2)),
                    Span::styled(segment, value_style),
                ])
            } else {
                Line::from(vec![
                    Span::raw(indent.clone()),
                    Span::styled(segment, value_style),
                ])
            }
        })
        .collect()
}

pub fn render(width: usize, theme: &Theme) -> RenderedHelp {
    let width = width.max(1);
    let inner_width = width.saturating_sub(4).max(1);
    let registry = commands::registry();
    let cmd_col = registry
        .iter()
        .map(|cmd| display_width(&cmd.display_label()))
        .max()
        .unwrap_or(16)
        .min((inner_width / 2).max(12));

    let mut command_lines = Vec::new();
    for command in registry {
        let label = command.display_label();
        let description = t!(command.description_key).to_string();
        command_lines.extend(aligned_rows(
            &label,
            &description,
            cmd_col,
            inner_width,
            theme,
        ));
    }

    let mut lines = Vec::new();
    lines.extend(box_lines(
        Some(t!("help.commands").as_ref()),
        None,
        command_lines,
        width,
        false,
        PanelTone::Default,
        theme,
    ));
    lines.push(Line::default());

    let binding_rows: Vec<(String, String)> = [
        ("shift+tab", "help.key_cycle_mode"),
        ("ctrl+b", "help.key_background"),
        ("ctrl+o", "help.key_brief"),
        ("esc", "help.key_esc"),
        ("ctrl+c", "help.key_ctrl_c"),
        ("pageup / pagedown", "help.key_scroll"),
        ("help.key_empty_input_condition", "help.key_footer"),
    ]
    .into_iter()
    .map(|(keys, label_key)| {
        let keys_text = if keys.starts_with("help.") {
            t!(keys).to_string()
        } else {
            keys.to_owned()
        };
        (keys_text, t!(label_key).to_string())
    })
    .collect();
    let key_col = binding_rows
        .iter()
        .map(|(keys, _)| display_width(keys))
        .max()
        .unwrap_or(16)
        .min((inner_width / 2).max(12));
    let key_lines = binding_rows
        .iter()
        .flat_map(|(binding_text, action_label)| {
            aligned_rows(binding_text, action_label, key_col, inner_width, theme)
        })
        .collect::<Vec<_>>();
    lines.extend(box_lines(
        Some(t!("help.keybindings").as_ref()),
        None,
        key_lines,
        width,
        false,
        PanelTone::Default,
        theme,
    ));

    RenderedHelp { lines }
}
