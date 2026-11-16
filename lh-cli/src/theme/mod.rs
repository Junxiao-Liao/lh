//! Themes: the semantic token vocabulary, built-ins, project theme files and
//! the configuration key. Loading falls back visibly on a malformed theme.

mod builtin;
mod config_key;
mod file;
mod load;
mod strings;
mod tokens;

pub use builtin::{BUILTIN_NAMES, builtin, default_theme};
pub use config_key::ThemeKey;
pub use file::parse_theme;
pub use load::{active_theme, available_themes, load_theme, themes_directory};
pub use tokens::{TOKEN_NAMES, Theme};