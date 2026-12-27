use std::{
    fs,
    path::{Path, PathBuf},
};

use super::{
    builtin,
    file::{LoadedTheme, parse_theme},
    tokens::Theme,
};
use crate::terminal::colors_unwanted;

fn theme_directories(workspace_root: &Path) -> [PathBuf; 3] {
    [
        lh_core::api::project_state::project_themes_directory(workspace_root),
        lh_core::api::project_state::read_only_project_themes_directory(workspace_root),
        lh_core::api::project_state::global_themes_directory(&crate::paths::home()),
    ]
}

pub fn load_theme(workspace_root: &Path, name: &str) -> Result<LoadedTheme, String> {
    if let Some(theme) = builtin::builtin(name) {
        return Ok(LoadedTheme {
            theme,
            problem: None,
        });
    }
    let file_name = format!("{name}.toml");
    let directories = theme_directories(workspace_root);
    let mut last_error = None;
    for directory in &directories {
        let path = directory.join(&file_name);
        if !path.is_file() {
            continue;
        }
        match fs::read_to_string(&path) {
            Ok(text) => return parse_theme(name, &text),
            Err(error) => {
                last_error = Some(
                    rust_i18n::t!(
                        "theme.not_readable",
                        name = name,
                        path = path.display().to_string(),
                        error = error.to_string()
                    )
                    .to_string(),
                );
            }
        }
    }
    Err(last_error.unwrap_or_else(|| {
        let path = directories[0].join(&file_name);
        rust_i18n::t!(
            "theme.not_readable",
            name = name,
            path = path.display().to_string(),
            error = "not found"
        )
        .to_string()
    }))
}

pub fn active_theme(workspace_root: &Path, configured: &str) -> (Theme, Option<String>) {
    match load_theme(workspace_root, configured) {
        Ok(loaded) if colors_unwanted() => (loaded.theme.without_backgrounds(), None),
        Ok(loaded) => (loaded.theme, None),
        Err(error) => (builtin::default_theme(), Some(error)),
    }
}

pub fn available_themes(workspace_root: &Path) -> Vec<String> {
    let mut names: Vec<String> = builtin::BUILTIN_NAMES
        .iter()
        .map(std::string::ToString::to_string)
        .collect();
    for directory in theme_directories(workspace_root) {
        if let Ok(entries) = fs::read_dir(directory) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|extension| extension.to_str()) == Some("toml")
                    && let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
                {
                    names.push(stem.to_owned());
                }
            }
        }
    }
    names.sort();
    names.dedup();
    names
}
