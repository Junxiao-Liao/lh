//! The built-in themes. `dark` is the default; `16-color` uses only the basic
//! ANSI palette for terminals without truecolor.

use ratatui::style::Color;

use super::tokens::Theme;

pub const BUILTIN_NAMES: &[&str] = &["dark", "light", "high-contrast", "16-color"];

pub fn builtin(name: &str) -> Option<Theme> {
    match name {
        "dark" => Some(dark()),
        "light" => Some(light()),
        "high-contrast" => Some(high_contrast()),
        "16-color" => Some(sixteen_color()),
        _ => None,
    }
}

/// The default theme, used when no theme is configured or a theme fails to load.
pub fn default_theme() -> Theme {
    dark()
}

fn dark() -> Theme {
    Theme {
        name: "dark".to_owned(),
        text: Color::Rgb(220, 220, 220),
        text_strong: Color::Rgb(255, 255, 255),
        text_muted: Color::Rgb(150, 150, 150),
        text_faint: Color::Rgb(100, 100, 100),
        accent: Color::Rgb(120, 180, 255),
        success: Color::Rgb(120, 200, 120),
        warning: Color::Rgb(220, 180, 90),
        error: Color::Rgb(230, 110, 110),
        diff_add: Color::Rgb(120, 200, 120),
        diff_remove: Color::Rgb(230, 110, 110),
        surface: Color::Rgb(24, 24, 28),
        surface_raised: Color::Rgb(38, 38, 44),
        border: Color::Rgb(70, 70, 78),
        border_focus: Color::Rgb(120, 180, 255),
    }
}

fn light() -> Theme {
    Theme {
        name: "light".to_owned(),
        text: Color::Rgb(30, 30, 30),
        text_strong: Color::Rgb(0, 0, 0),
        text_muted: Color::Rgb(90, 90, 90),
        text_faint: Color::Rgb(140, 140, 140),
        accent: Color::Rgb(20, 90, 200),
        success: Color::Rgb(20, 130, 40),
        warning: Color::Rgb(170, 120, 0),
        error: Color::Rgb(200, 40, 40),
        diff_add: Color::Rgb(20, 130, 40),
        diff_remove: Color::Rgb(200, 40, 40),
        surface: Color::Rgb(250, 250, 250),
        surface_raised: Color::Rgb(235, 235, 238),
        border: Color::Rgb(200, 200, 205),
        border_focus: Color::Rgb(20, 90, 200),
    }
}

fn high_contrast() -> Theme {
    Theme {
        name: "high-contrast".to_owned(),
        text: Color::White,
        text_strong: Color::White,
        text_muted: Color::Gray,
        text_faint: Color::DarkGray,
        accent: Color::Yellow,
        success: Color::Green,
        warning: Color::Yellow,
        error: Color::Red,
        diff_add: Color::Green,
        diff_remove: Color::Red,
        surface: Color::Black,
        surface_raised: Color::Black,
        border: Color::White,
        border_focus: Color::Yellow,
    }
}

fn sixteen_color() -> Theme {
    Theme {
        name: "16-color".to_owned(),
        text: Color::Gray,
        text_strong: Color::White,
        text_muted: Color::DarkGray,
        text_faint: Color::DarkGray,
        accent: Color::Cyan,
        success: Color::Green,
        warning: Color::Yellow,
        error: Color::Red,
        diff_add: Color::Green,
        diff_remove: Color::Red,
        surface: Color::Black,
        surface_raised: Color::Black,
        border: Color::DarkGray,
        border_focus: Color::Cyan,
    }
}