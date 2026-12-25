use std::str::FromStr;

use ratatui::style::Color;
use rust_i18n::t;

use super::{
    strings::{EXPECTED_TABLE, INVALID_COLOR, INVALID_FILE, MISSING_TOKEN},
    tokens::{RowFocus, TOKEN_NAMES, Theme},
};

pub fn parse_theme(name: &str, text: &str) -> Result<Theme, String> {
    let value: toml::Value = toml::from_str(text)
        .map_err(|error| t!(INVALID_FILE, name = name, detail = error.to_string()).to_string())?;
    let table = value.as_table().ok_or_else(|| {
        t!(
            INVALID_FILE,
            name = name,
            detail = t!(EXPECTED_TABLE).as_ref()
        )
        .to_string()
    })?;
    let mut colors = Vec::new();
    for token in TOKEN_NAMES {
        let color_text = table
            .get(*token)
            .and_then(toml::Value::as_str)
            .ok_or_else(|| t!(MISSING_TOKEN, name = name, token = *token).to_string())?;
        let color = Color::from_str(color_text).map_err(|_| {
            t!(
                INVALID_COLOR,
                name = name,
                token = *token,
                value = color_text
            )
            .to_string()
        })?;
        colors.push(color);
    }
    let mut theme = theme_from_colors(name, colors);
    for (token, apply) in optional_token_applications() {
        if let Some(color) = optional_color(name, table, token)? {
            apply(&mut theme, color);
        }
    }
    Ok(theme)
}

fn optional_color(
    name: &str,
    table: &toml::value::Table,
    token: &str,
) -> Result<Option<Color>, String> {
    let Some(value) = table.get(token) else {
        return Ok(None);
    };
    let text = value.as_str().unwrap_or_default();
    Color::from_str(text).map(Some).map_err(|_| {
        t!(
            INVALID_COLOR,
            name = name,
            token = token,
            value = value.to_string()
        )
        .to_string()
    })
}

type OptionalTokenApplication = (&'static str, fn(&mut Theme, Color));

fn optional_token_applications() -> Vec<OptionalTokenApplication> {
    vec![
        ("title", |theme, color| theme.title = color),
        ("accent-secondary", |theme, color| {
            theme.accent_secondary = color;
        }),
        ("row-focus-bg", |theme, color| {
            theme.row_focus = RowFocus::from_background(color);
        }),
        ("pill-active-bg", |theme, color| {
            theme.pill_active_bg = color;
        }),
        ("pill-active-fg", |theme, color| {
            theme.pill_active_fg = color;
        }),
        ("diff-add-bg", |theme, color| theme.diff_add_bg = color),
        ("diff-remove-bg", |theme, color| {
            theme.diff_remove_bg = color;
        }),
        ("scrollbar-track", |theme, color| {
            theme.scrollbar_track = color;
        }),
        ("scrollbar-thumb", |theme, color| {
            theme.scrollbar_thumb = color;
        }),
    ]
}

fn theme_from_colors(name: &str, colors: Vec<Color>) -> Theme {
    let mut colors = colors.into_iter();
    let mut next = || colors.next().unwrap_or(Color::Reset);
    let text = next();
    let text_strong = next();
    let text_muted = next();
    let text_faint = next();
    let accent = next();
    let success = next();
    let warning = next();
    let error = next();
    let diff_add = next();
    let diff_remove = next();
    let surface = next();
    let surface_raised = next();
    let border = next();
    let border_focus = next();
    Theme {
        name: name.to_owned(),
        text,
        text_strong,
        text_muted,
        text_faint,
        accent,
        accent_secondary: accent,
        title: accent,
        success,
        warning,
        error,
        diff_add,
        diff_remove,
        diff_add_bg: Color::Reset,
        diff_remove_bg: Color::Reset,
        surface,
        surface_raised,
        border,
        border_focus,
        row_focus: RowFocus::from_background(surface_raised),
        pill_active_bg: accent,
        pill_active_fg: if surface != Color::Reset {
            surface
        } else {
            Color::Black
        },
        scrollbar_track: border,
        scrollbar_thumb: text_muted,
    }
}
