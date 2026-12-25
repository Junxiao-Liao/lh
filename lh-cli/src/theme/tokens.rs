use ratatui::style::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowFocus {
    Reversed,
    Filled(Color),
    Hidden,
}

impl RowFocus {
    pub fn from_background(color: Color) -> Self {
        match color {
            Color::Reset => Self::Reversed,
            color => Self::Filled(color),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub text: Color,
    pub text_strong: Color,
    pub text_muted: Color,
    pub text_faint: Color,
    pub accent: Color,
    pub accent_secondary: Color,
    pub title: Color,
    pub success: Color,
    pub warning: Color,
    pub error: Color,
    pub diff_add: Color,
    pub diff_remove: Color,
    pub diff_add_bg: Color,
    pub diff_remove_bg: Color,
    pub surface: Color,
    pub surface_raised: Color,
    pub border: Color,
    pub border_focus: Color,
    pub row_focus: RowFocus,
    pub pill_active_bg: Color,
    pub pill_active_fg: Color,
    pub scrollbar_track: Color,
    pub scrollbar_thumb: Color,
}

pub const TOKEN_NAMES: &[&str] = &[
    "text",
    "text-strong",
    "text-muted",
    "text-faint",
    "accent",
    "success",
    "warning",
    "error",
    "diff-add",
    "diff-remove",
    "surface",
    "surface-raised",
    "border",
    "border-focus",
];

impl Theme {
    pub fn without_backgrounds(self) -> Self {
        Self {
            surface: Color::Reset,
            surface_raised: Color::Reset,
            row_focus: RowFocus::Reversed,
            ..self
        }
    }
}
