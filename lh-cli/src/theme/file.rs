use std::str::FromStr;

use ratatui::style::Color;
use rust_i18n::t;

use super::{
    builtin::default_theme,
    strings::{DEFAULT_COLORS_USED, EXPECTED_TABLE, INVALID_FILE},
    tokens::{RowFocus, TOKEN_NAMES, Theme},
};

pub struct LoadedTheme {
    pub theme: Theme,
    pub problem: Option<String>,
}

pub fn parse_theme(name: &str, text: &str) -> Result<LoadedTheme, String> {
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
    let mut wrong_tokens = Vec::new();
    let mut color_of = |token: &'static str| {
        let color = table
            .get(token)
            .and_then(toml::Value::as_str)
            .and_then(|text| Color::from_str(text).ok());
        if color.is_none() {
            wrong_tokens.push(token);
        }
        color
    };
    let colors = TOKEN_NAMES
        .iter()
        .zip(required_colors(&default_theme()))
        .map(|(token, default)| color_of(token).unwrap_or(default))
        .collect();
    let mut theme = theme_from_colors(name, colors);
    for (token, apply) in optional_token_applications() {
        if table.contains_key(token)
            && let Some(color) = color_of(token)
        {
            apply(&mut theme, color);
        }
    }
    let problem = (!wrong_tokens.is_empty()).then(|| {
        t!(
            DEFAULT_COLORS_USED,
            name = name,
            tokens = wrong_tokens.join(", ")
        )
        .to_string()
    });
    Ok(LoadedTheme { theme, problem })
}

fn required_colors(theme: &Theme) -> [Color; 14] {
    [
        theme.text,
        theme.text_strong,
        theme.text_muted,
        theme.text_faint,
        theme.accent,
        theme.success,
        theme.warning,
        theme.error,
        theme.diff_add,
        theme.diff_remove,
        theme.surface,
        theme.surface_raised,
        theme.border,
        theme.border_focus,
    ]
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
