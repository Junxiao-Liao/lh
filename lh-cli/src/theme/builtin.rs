use ratatui::style::Color;

use super::tokens::Theme;

pub const BUILTIN_NAMES: &[&str] = &["auto", "dark", "light", "high-contrast", "16-color"];

pub fn builtin(name: &str) -> Option<Theme> {
    match name {
        "auto" => Some(auto()),
        "dark" => Some(dark()),
        "light" => Some(light()),
        "high-contrast" => Some(high_contrast()),
        "16-color" => Some(sixteen_color()),
        _ => None,
    }
}

pub fn default_theme() -> Theme {
    auto()
}

fn auto() -> Theme {
    Theme {
        name: "auto".to_owned(),
        text: Color::Reset,
        text_strong: Color::Reset,
        text_muted: Color::DarkGray,
        text_faint: Color::DarkGray,
        accent: Color::Cyan,
        success: Color::Green,
        warning: Color::Yellow,
        error: Color::Red,
        diff_add: Color::Green,
        diff_remove: Color::Red,
        surface: Color::Reset,
        surface_raised: Color::Reset,
        border: Color::DarkGray,
        border_focus: Color::Cyan,
    }
}

fn dark() -> Theme {
    Theme {
        name: "dark".to_owned(),
        text: Color::Rgb(220, 220, 224),
        text_strong: Color::Rgb(250, 250, 252),
        text_muted: Color::Rgb(150, 154, 162),
        text_faint: Color::Rgb(104, 108, 118),
        accent: Color::Rgb(120, 180, 255),
        success: Color::Rgb(120, 200, 120),
        warning: Color::Rgb(225, 180, 88),
        error: Color::Rgb(235, 110, 110),
        diff_add: Color::Rgb(120, 200, 120),
        diff_remove: Color::Rgb(235, 110, 110),
        surface: Color::Rgb(22, 24, 28),
        surface_raised: Color::Rgb(34, 37, 44),
        border: Color::Rgb(70, 74, 84),
        border_focus: Color::Rgb(120, 180, 255),
    }
}

fn light() -> Theme {
    Theme {
        name: "light".to_owned(),
        text: Color::Rgb(30, 32, 36),
        text_strong: Color::Rgb(8, 10, 14),
        text_muted: Color::Rgb(92, 96, 104),
        text_faint: Color::Rgb(138, 142, 150),
        accent: Color::Rgb(18, 92, 198),
        success: Color::Rgb(20, 128, 46),
        warning: Color::Rgb(166, 112, 0),
        error: Color::Rgb(198, 42, 42),
        diff_add: Color::Rgb(20, 128, 46),
        diff_remove: Color::Rgb(198, 42, 42),
        surface: Color::Rgb(250, 250, 252),
        surface_raised: Color::Rgb(236, 238, 242),
        border: Color::Rgb(196, 200, 208),
        border_focus: Color::Rgb(18, 92, 198),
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
