//! Extension discovery: enumerate the user directory, the project directory and
//! explicit development paths, reading each manifest as data. A missing or
//! malformed extension is reported by name and never blocks the others.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{
    extensions::{error::ExtensionError, manifest::Manifest},
    project_state::{project_extensions_directory, user_extensions_directory},
};

use super::schema;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    User,
    Project,
    Explicit,
}

#[derive(Clone, Debug)]
pub struct DiscoveredExtension {
    pub directory: PathBuf,
    pub manifest: Manifest,
    pub source: SourceKind,
}

pub fn discover(
    workspace_root: &Path,
    home: &Path,
    explicit: &[PathBuf],
) -> Vec<Result<DiscoveredExtension, ExtensionError>> {
    let mut results = Vec::new();
    for directory in extension_directories(&user_extensions_directory(home)) {
        results.push(load_one(directory, SourceKind::User));
    }
    for directory in extension_directories(&project_extensions_directory(workspace_root)) {
        results.push(load_one(directory, SourceKind::Project));
    }
    for path in explicit {
        results.push(load_one(path.clone(), SourceKind::Explicit));
    }
    results
}

fn extension_directories(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut directories: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_dir()
                && !path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with('.'))
        })
        .collect();
    directories.sort();
    directories
}

fn load_one(directory: PathBuf, source: SourceKind) -> Result<DiscoveredExtension, ExtensionError> {
    let name = directory
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| directory.display().to_string());
    let manifest_path = directory.join("extension.toml");
    let text =
        fs::read_to_string(&manifest_path).map_err(|error| ExtensionError::DiscoveryRead {
            name: name.clone(),
            detail: error.to_string(),
        })?;
    let manifest = schema::parse(&text).map_err(|error| ExtensionError::Manifest {
        name: name.clone(),
        detail: format!("{}: {error}", manifest_path.display()),
    })?;
    Ok(DiscoveredExtension {
        directory,
        manifest,
        source,
    })
}
