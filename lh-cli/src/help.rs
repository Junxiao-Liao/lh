use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    commands,
    theme::Theme,
    ui::{PanelTone, box_lines, truncate_ellipsis},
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

pub fn render(width: usize, theme: &Theme) -> RenderedHelp {
    let width = width.max(1);
    let inner_width = width.saturating_sub(4).max(1);
    let registry = commands::registry();
    let cmd_col = registry
        .iter()
        .map(|cmd| cmd.display_label().len())
        .max()
        .unwrap_or(16)
        .min(30);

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
        .map(|(keys, _)| keys.len())
        .max()
        .unwrap_or(16)
        .min(30);
    let key_lines = binding_rows
        .iter()
        .map(|(binding_text, action_label)| {
            aligned_row(
                binding_text,
                action_label,
                key_col,
                inner_width,
                false,
                false,
                theme,
            )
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
