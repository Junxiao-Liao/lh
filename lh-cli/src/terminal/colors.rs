use std::sync::LazyLock;

use crossterm::style::force_color_output;
use ratatui::{
    buffer::Buffer,
    style::{Color, Modifier},
};

use crate::theme::Theme;

static COLORS_UNWANTED: LazyLock<bool> =
    LazyLock::new(|| std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty()));

pub fn colors_unwanted() -> bool {
    *COLORS_UNWANTED
}

pub fn keep_text_attributes() {
    if colors_unwanted() {
        force_color_output(true);
    }
}

pub fn drop_unwanted_colors(buffer: &mut Buffer, theme: &Theme) {
    if !colors_unwanted() {
        return;
    }
    for cell in &mut buffer.content {
        if cell.fg != Color::Reset && [theme.text_faint, theme.border].contains(&cell.fg) {
            cell.modifier.insert(Modifier::DIM);
        }
        cell.fg = Color::Reset;
        cell.bg = Color::Reset;
    }
}
