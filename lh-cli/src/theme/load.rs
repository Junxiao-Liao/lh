//! Theme discovery and loading. Built-ins are always available; project themes
//! live at `.agents/themes/<name>.toml`. A malformed or missing theme falls
//! back to `dark` with a visible diagnostic rather than failing the UI.

use std::{fs, path::Path};

use super::{builtin, file::parse_theme, tokens::Theme};

pub fn themes_directory(workspace_root: &Path) -> std::path::PathBuf {
    workspace_root.join(".agents/themes")
}

/// Loads a theme by name: a built-in, then a project file. The error names the
/// theme and the reason.
pub fn load_theme(workspace_root: &Path, name: &str) -> Result<Theme, String> {
    if let Some(theme) = builtin::builtin(name) {
        return Ok(theme);
    }
    let path = themes_directory(workspace_root).join(format!("{name}.toml"));
    let text = fs::read_to_string(&path).map_err(|error| {
        format!("theme {name} is not built in and {} cannot be read: {error}", path.display())
    })?;
    parse_theme(name, &text)
}

/// The active theme with an optional fallback diagnostic. An unknown or
/// malformed configured theme never crashes the UI.
pub fn active_theme(workspace_root: &Path, configured: &str) -> (Theme, Option<String>) {
    match load_theme(workspace_root, configured) {
        Ok(theme) => (theme, None),
        Err(error) => (builtin::default_theme(), Some(error)),
    }
}

/// The selectable theme names: built-ins plus valid project theme files.
pub fn available_themes(workspace_root: &Path) -> Vec<String> {
    let mut names: Vec<String> = builtin::BUILTIN_NAMES.iter().map(|name| name.to_string()).collect();
    if let Ok(entries) = fs::read_dir(themes_directory(workspace_root)) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|extension| extension.to_str()) == Some("toml")
                && let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
                && load_theme(workspace_root, stem).is_ok()
            {
                names.push(stem.to_owned());
            }
        }
    }
    names.sort();
    names.dedup();
    names
}