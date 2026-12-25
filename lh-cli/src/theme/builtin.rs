use ratatui::style::Color;

use super::tokens::{RowFocus, Theme};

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
        text_muted: Color::Reset,
        text_faint: Color::DarkGray,
        accent: Color::Cyan,
        accent_secondary: Color::Magenta,
        title: Color::LightBlue,
        success: Color::Green,
        warning: Color::Yellow,
        error: Color::Red,
        diff_add: Color::Green,
        diff_remove: Color::Red,
        diff_add_bg: Color::Reset,
        diff_remove_bg: Color::Reset,
        surface: Color::Reset,
        surface_raised: Color::Reset,
        border: Color::DarkGray,
        border_focus: Color::Cyan,
        row_focus: RowFocus::Reversed,
        pill_active_bg: Color::Cyan,
        pill_active_fg: Color::Reset,
        scrollbar_track: Color::DarkGray,
        scrollbar_thumb: Color::Reset,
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
        accent_secondary: Color::Rgb(186, 152, 245),
        title: Color::Rgb(138, 198, 255),
        success: Color::Rgb(120, 200, 120),
        warning: Color::Rgb(225, 180, 88),
        error: Color::Rgb(235, 110, 110),
        diff_add: Color::Rgb(120, 200, 120),
        diff_remove: Color::Rgb(235, 110, 110),
        diff_add_bg: Color::Rgb(24, 46, 32),
        diff_remove_bg: Color::Rgb(54, 24, 28),
        surface: Color::Rgb(22, 24, 28),
        surface_raised: Color::Rgb(34, 37, 44),
        border: Color::Rgb(70, 74, 84),
        border_focus: Color::Rgb(120, 180, 255),
        row_focus: RowFocus::Filled(Color::Rgb(38, 44, 58)),
        pill_active_bg: Color::Rgb(120, 180, 255),
        pill_active_fg: Color::Rgb(16, 20, 28),
        scrollbar_track: Color::Rgb(52, 56, 66),
        scrollbar_thumb: Color::Rgb(118, 126, 142),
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
        accent_secondary: Color::Rgb(122, 56, 168),
        title: Color::Rgb(16, 78, 176),
        success: Color::Rgb(20, 128, 46),
        warning: Color::Rgb(166, 112, 0),
        error: Color::Rgb(198, 42, 42),
        diff_add: Color::Rgb(20, 128, 46),
        diff_remove: Color::Rgb(198, 42, 42),
        diff_add_bg: Color::Rgb(228, 246, 232),
        diff_remove_bg: Color::Rgb(252, 232, 234),
        surface: Color::Rgb(250, 250, 252),
        surface_raised: Color::Rgb(236, 238, 242),
        border: Color::Rgb(196, 200, 208),
        border_focus: Color::Rgb(18, 92, 198),
        row_focus: RowFocus::Filled(Color::Rgb(224, 232, 246)),
        pill_active_bg: Color::Rgb(18, 92, 198),
        pill_active_fg: Color::Rgb(250, 250, 252),
        scrollbar_track: Color::Rgb(210, 214, 222),
        scrollbar_thumb: Color::Rgb(130, 136, 148),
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
        accent_secondary: Color::Magenta,
        title: Color::Cyan,
        success: Color::Green,
        warning: Color::Yellow,
        error: Color::Red,
        diff_add: Color::Green,
        diff_remove: Color::Red,
        diff_add_bg: Color::Black,
        diff_remove_bg: Color::Black,
        surface: Color::Black,
        surface_raised: Color::Black,
        border: Color::White,
        border_focus: Color::Yellow,
        row_focus: RowFocus::Filled(Color::DarkGray),
        pill_active_bg: Color::Yellow,
        pill_active_fg: Color::Black,
        scrollbar_track: Color::DarkGray,
        scrollbar_thumb: Color::White,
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
        accent_secondary: Color::Magenta,
        title: Color::Blue,
        success: Color::Green,
        warning: Color::Yellow,
        error: Color::Red,
        diff_add: Color::Green,
        diff_remove: Color::Red,
        diff_add_bg: Color::Black,
        diff_remove_bg: Color::Black,
        surface: Color::Black,
        surface_raised: Color::Black,
        border: Color::DarkGray,
        border_focus: Color::Cyan,
        row_focus: RowFocus::Filled(Color::DarkGray),
        pill_active_bg: Color::Cyan,
        pill_active_fg: Color::Black,
        scrollbar_track: Color::DarkGray,
        scrollbar_thumb: Color::Gray,
    }
}
