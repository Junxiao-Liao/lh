//! Theme file parsing and validation. A project theme is a TOML table naming
//! every semantic token; a missing token or unparseable color is an error the
//! caller turns into a visible fallback, never a crash.

use std::str::FromStr;

use ratatui::style::Color;
use rust_i18n::t;

use super::{
    strings::{INVALID_COLOR, INVALID_FILE, MISSING_TOKEN},
    tokens::{TOKEN_NAMES, Theme},
};

pub fn parse_theme(name: &str, text: &str) -> Result<Theme, String> {
    let value: toml::Value =
        toml::from_str(text).map_err(|error| t!(INVALID_FILE, name = name, detail = error.to_string()).to_string())?;
    let table = value
        .as_table()
        .ok_or_else(|| t!(INVALID_FILE, name = name, detail = "expected a table").to_string())?;
    let mut colors = Vec::new();
    for token in TOKEN_NAMES {
        let color_text = table
            .get(*token)
            .and_then(toml::Value::as_str)
            .ok_or_else(|| t!(MISSING_TOKEN, name = name, token = *token).to_string())?;
        let color = Color::from_str(color_text)
            .map_err(|_| t!(INVALID_COLOR, name = name, token = *token, value = color_text).to_string())?;
        colors.push(color);
    }
    Ok(theme_from_colors(name, colors))
}

fn theme_from_colors(name: &str, colors: Vec<Color>) -> Theme {
    let mut colors = colors.into_iter();
    let mut next = || colors.next().unwrap_or(Color::Reset);
    Theme {
        name: name.to_owned(),
        text: next(),
        text_strong: next(),
        text_muted: next(),
        text_faint: next(),
        accent: next(),
        success: next(),
        warning: next(),
        error: next(),
        diff_add: next(),
        diff_remove: next(),
        surface: next(),
        surface_raised: next(),
        border: next(),
        border_focus: next(),
    }
}