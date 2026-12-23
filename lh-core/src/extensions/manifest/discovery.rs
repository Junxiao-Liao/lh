use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use crate::{
    extensions::{error::ExtensionError, manifest::Manifest},
    project_state::{
        legacy_project_extensions_directory, legacy_project_extensions_overrides_directory,
        project_extensions_directory, project_extensions_overrides_directory,
        user_extensions_directory, user_extensions_overrides_directory,
    },
};

use super::schema;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    User,
    UserOverride,
    Project,
    ProjectOverride,
    Explicit,
}

impl SourceKind {
    pub fn is_project(self) -> bool {
        matches!(self, Self::Project | Self::ProjectOverride)
    }

    pub fn is_override(self) -> bool {
        matches!(self, Self::UserOverride | Self::ProjectOverride)
    }

    pub fn label(self) -> String {
        use crate::extensions::strings::{
            LAYER_EXPLICIT, LAYER_PROJECT, LAYER_PROJECT_OVERRIDE, LAYER_USER, LAYER_USER_OVERRIDE,
        };
        use rust_i18n::t;
        match self {
            Self::User => t!(LAYER_USER).to_string(),
            Self::UserOverride => t!(LAYER_USER_OVERRIDE).to_string(),
            Self::Project => t!(LAYER_PROJECT).to_string(),
            Self::ProjectOverride => t!(LAYER_PROJECT_OVERRIDE).to_string(),
            Self::Explicit => t!(LAYER_EXPLICIT).to_string(),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct DiscoveredExtension {
    pub directory: PathBuf,
    pub manifest: Manifest,
    pub raw_manifest: String,
    pub source: SourceKind,
}

pub(crate) fn discover(
    workspace_root: &Path,
    home: &Path,
    explicit: &[PathBuf],
) -> Vec<Result<DiscoveredExtension, ExtensionError>> {
    let mut results = Vec::new();
    let mut seen_names = HashSet::new();

    let mut push_one = |directory: PathBuf, source: SourceKind| match load_one(directory, source) {
        Ok(discovered) => {
            if seen_names.insert(discovered.manifest.name.clone()) {
                results.push(Ok(discovered));
            }
        }
        Err(error) => results.push(Err(error)),
    };

    for path in explicit {
        push_one(path.clone(), SourceKind::Explicit);
    }
    for directory in extension_directories(&project_extensions_overrides_directory(workspace_root))
    {
        push_one(directory, SourceKind::ProjectOverride);
    }
    for directory in extension_directories(&project_extensions_directory(workspace_root)) {
        push_one(directory, SourceKind::Project);
    }
    for directory in extension_directories(&legacy_project_extensions_overrides_directory(
        workspace_root,
    )) {
        push_one(directory, SourceKind::ProjectOverride);
    }
    for directory in extension_directories(&legacy_project_extensions_directory(workspace_root)) {
        push_one(directory, SourceKind::Project);
    }
    for directory in extension_directories(&user_extensions_overrides_directory(home)) {
        push_one(directory, SourceKind::UserOverride);
    }
    for directory in extension_directories(&user_extensions_directory(home)) {
        push_one(directory, SourceKind::User);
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
    let name = directory.file_name().map_or_else(
        || directory.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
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
        raw_manifest: text,
        source,
    })
}
