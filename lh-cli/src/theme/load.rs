use std::{fs, path::Path};

use super::{builtin, file::parse_theme, tokens::Theme};

pub fn themes_directory(workspace_root: &Path) -> std::path::PathBuf {
    workspace_root.join(".agents/themes")
}

pub fn load_theme(workspace_root: &Path, name: &str) -> Result<Theme, String> {
    if let Some(theme) = builtin::builtin(name) {
        return Ok(theme);
    }
    let path = themes_directory(workspace_root).join(format!("{name}.toml"));
    let text = fs::read_to_string(&path).map_err(|error| {
        rust_i18n::t!(
            "theme.not_readable",
            name = name,
            path = path.display().to_string(),
            error = error.to_string()
        )
        .to_string()
    })?;
    parse_theme(name, &text)
}

pub fn active_theme(workspace_root: &Path, configured: &str) -> (Theme, Option<String>) {
    match load_theme(workspace_root, configured) {
        Ok(theme) => (theme, None),
        Err(error) => (builtin::default_theme(), Some(error)),
    }
}

pub fn available_themes(workspace_root: &Path) -> Vec<String> {
    let mut names: Vec<String> = builtin::BUILTIN_NAMES
        .iter()
        .map(|name| name.to_string())
        .collect();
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
