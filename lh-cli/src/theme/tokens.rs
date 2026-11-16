//! The semantic token vocabulary. A theme maps each token to a color; surfaces
//! name tokens, never raw colors, so a theme swap restyles everything.

use ratatui::style::Color;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub text: Color,
    pub text_strong: Color,
    pub text_muted: Color,
    pub text_faint: Color,
    pub accent: Color,
    pub success: Color,
    pub warning: Color,
    pub error: Color,
    pub diff_add: Color,
    pub diff_remove: Color,
    pub surface: Color,
    pub surface_raised: Color,
    pub border: Color,
    pub border_focus: Color,
}

/// The token names a theme file must define, in display order.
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