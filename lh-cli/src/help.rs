use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    commands,
    theme::Theme,
    ui::{display_width, render_section_header, wrap_line},
};

const KEYS: [(&str, &str); 11] = [
    ("help.keys_newline", "help.key_newline"),
    ("↑ ↓", "help.key_history"),
    ("@", "help.key_files"),
    ("shift+tab", "help.key_mode"),
    ("esc", "help.key_esc"),
    ("esc esc", "help.key_esc_esc"),
    ("ctrl+c", "help.key_ctrl_c"),
    ("ctrl+b", "help.key_background"),
    ("ctrl+o", "help.key_brief"),
    ("pageup pagedown", "help.key_scroll"),
    ("help.keys_tasks", "help.key_tasks"),
];
const GUTTER: &str = "  ";
const COLUMN_GAP: usize = 2;
const SMALLEST_TEXT_WIDTH: usize = 16;

pub fn render(width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let keys: Vec<(String, String)> = KEYS
        .into_iter()
        .map(|(keys, text)| (t!(keys).to_string(), t!(text).to_string()))
        .collect();
    let commands: Vec<(String, String)> = commands::registry()
        .into_iter()
        .map(|command| {
            let text = t!(command.description_key).to_string();
            (command.display_label(), text)
        })
        .collect();
    let name_width = keys
        .iter()
        .chain(&commands)
        .map(|(name, _)| display_width(name))
        .max()
        .unwrap_or_default();
    let row = |(name, text): &(String, String)| row_lines(name, text, name_width, width, theme);
    let mut lines = vec![render_section_header(&t!("help.keys"), theme)];
    lines.extend(keys.iter().flat_map(row));
    lines.push(Line::default());
    lines.push(render_section_header(&t!("help.commands"), theme));
    lines.extend(commands.iter().flat_map(row));
    lines
}

fn row_lines(
    name: &str,
    text: &str,
    name_width: usize,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let taken = GUTTER.len() + name_width + COLUMN_GAP;
    let text_width = width.saturating_sub(taken).max(SMALLEST_TEXT_WIDTH);
    let name_style = Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD);
    wrap_line(text, text_width)
        .into_iter()
        .enumerate()
        .map(|(index, line)| {
            let name = if index == 0 { name } else { "" };
            let padding = name_width + COLUMN_GAP - display_width(name);
            Line::from(vec![
                Span::raw(GUTTER),
                Span::styled(name.to_owned(), name_style),
                Span::raw(" ".repeat(padding)),
                Span::styled(line, Style::default().fg(theme.text)),
            ])
        })
        .collect()
}
