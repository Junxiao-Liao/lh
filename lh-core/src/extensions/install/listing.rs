use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use rust_i18n::t;

use crate::{
    extensions::{
        loader::source_hash,
        manifest::{self, TrustStore},
    },
    project_state::{
        is_read_only_project_path, legacy_project_extensions_directory,
        legacy_project_extensions_overrides_directory, project_extensions_directory,
        project_extensions_overrides_directory, user_extensions_directory,
        user_extensions_overrides_directory,
    },
};

use super::{
    source::validate_extension_name,
    store::InstallStore,
    types::{InstallError, InstallRecord, InstallScope, ListedExtension},
};

pub(crate) async fn list_extensions(
    workspace_root: &Path,
    home: &Path,
    user_store: &InstallStore,
    project_store: &InstallStore,
    trust_store: &TrustStore,
) -> Result<Vec<ListedExtension>, InstallError> {
    let user_records: HashMap<String, InstallRecord> = user_store
        .list()
        .await?
        .into_iter()
        .map(|record| (record.extension_name.clone(), record))
        .collect();
    let project_records: HashMap<String, InstallRecord> = project_store
        .list()
        .await?
        .into_iter()
        .map(|record| (record.extension_name.clone(), record))
        .collect();
    let trust_map: HashMap<String, String> = trust_store
        .list()
        .await?
        .into_iter()
        .map(|record| (record.name, record.source_hash))
        .collect();

    let workspace_root = workspace_root.to_path_buf();
    let home = home.to_path_buf();
    let err_path = project_extensions_directory(&workspace_root);
    tokio::task::spawn_blocking(move || {
        scan_installed_extensions(
            &workspace_root,
            &home,
            &user_records,
            &project_records,
            &trust_map,
        )
    })
    .await
    .map_err(|error| InstallError::Io {
        operation: t!(crate::extensions::strings::INSTALL_OPERATION_LIST),
        path: err_path,
        detail: error.to_string(),
    })
}

pub(crate) fn locate_extension(
    workspace_root: &Path,
    home: &Path,
    name: &str,
    scope: Option<InstallScope>,
) -> Option<(PathBuf, InstallScope, bool)> {
    let validated = validate_extension_name(name.trim()).ok()?;
    let candidates: Vec<(PathBuf, InstallScope, bool)> = match scope {
        Some(InstallScope::Project) => vec![
            (
                project_extensions_overrides_directory(workspace_root).join(&validated),
                InstallScope::Project,
                true,
            ),
            (
                project_extensions_directory(workspace_root).join(&validated),
                InstallScope::Project,
                false,
            ),
            (
                legacy_project_extensions_overrides_directory(workspace_root).join(&validated),
                InstallScope::Project,
                true,
            ),
            (
                legacy_project_extensions_directory(workspace_root).join(&validated),
                InstallScope::Project,
                false,
            ),
        ],
        Some(InstallScope::User) => vec![
            (
                user_extensions_overrides_directory(home).join(&validated),
                InstallScope::User,
                true,
            ),
            (
                user_extensions_directory(home).join(&validated),
                InstallScope::User,
                false,
            ),
        ],
        None => vec![
            (
                project_extensions_overrides_directory(workspace_root).join(&validated),
                InstallScope::Project,
                true,
            ),
            (
                project_extensions_directory(workspace_root).join(&validated),
                InstallScope::Project,
                false,
            ),
            (
                legacy_project_extensions_overrides_directory(workspace_root).join(&validated),
                InstallScope::Project,
                true,
            ),
            (
                legacy_project_extensions_directory(workspace_root).join(&validated),
                InstallScope::Project,
                false,
            ),
            (
                user_extensions_overrides_directory(home).join(&validated),
                InstallScope::User,
                true,
            ),
            (
                user_extensions_directory(home).join(&validated),
                InstallScope::User,
                false,
            ),
        ],
    };
    candidates
        .into_iter()
        .find(|(path, _, _)| path.join("extension.toml").is_file())
}

fn scan_installed_extensions(
    workspace_root: &Path,
    home: &Path,
    user_records: &HashMap<String, InstallRecord>,
    project_records: &HashMap<String, InstallRecord>,
    trust_map: &HashMap<String, String>,
) -> Vec<ListedExtension> {
    let layers = [
        (
            InstallScope::Project,
            true,
            t!(crate::extensions::strings::LAYER_PROJECT_OVERRIDE).to_string(),
            project_extensions_overrides_directory(workspace_root),
            None,
        ),
        (
            InstallScope::Project,
            false,
            t!(crate::extensions::strings::LAYER_PROJECT).to_string(),
            project_extensions_directory(workspace_root),
            Some(project_records),
        ),
        (
            InstallScope::Project,
            true,
            t!(crate::extensions::strings::LAYER_PROJECT_OVERRIDE).to_string(),
            legacy_project_extensions_overrides_directory(workspace_root),
            None,
        ),
        (
            InstallScope::Project,
            false,
            t!(crate::extensions::strings::LAYER_PROJECT).to_string(),
            legacy_project_extensions_directory(workspace_root),
            Some(project_records),
        ),
        (
            InstallScope::User,
            true,
            t!(crate::extensions::strings::LAYER_USER_OVERRIDE).to_string(),
            user_extensions_overrides_directory(home),
            None,
        ),
        (
            InstallScope::User,
            false,
            t!(crate::extensions::strings::LAYER_USER).to_string(),
            user_extensions_directory(home),
            Some(user_records),
        ),
    ];

    let mut active_owner: HashMap<String, String> = HashMap::new();
    let mut listed = Vec::new();
    for (scope, is_override, layer_label, root, records) in layers {
        for directory in extension_subdirectories(&root) {
            let fallback_name = directory.file_name().map_or_else(
                || directory.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            );
            let inspected =
                inspect_extension_directory(&directory, &fallback_name, scope, trust_map);
            let shadowed_by = if inspected.manifest_error.is_none() {
                if let Some(winner) = active_owner.get(&inspected.name) {
                    Some(winner.clone())
                } else {
                    active_owner.insert(inspected.name.clone(), layer_label.clone());
                    None
                }
            } else {
                None
            };
            let provenance = records.and_then(|map| {
                map.get(&inspected.name)
                    .or_else(|| map.get(&fallback_name))
                    .cloned()
            });
            listed.push(ListedExtension {
                name: inspected.name,
                version: inspected.version,
                scope,
                is_override,
                shadowed_by,
                read_only: is_read_only_project_path(workspace_root, &directory),
                directory,
                provenance,
                trusted: inspected.trusted,
                manifest_error: inspected.manifest_error,
            });
        }
    }
    listed.sort_by(|left, right| {
        left.scope
            .cmp(&right.scope)
            .then(left.is_override.cmp(&right.is_override).reverse())
            .then(left.name.cmp(&right.name))
    });
    listed
}

struct InspectedExtension {
    name: String,
    version: Option<String>,
    manifest_error: Option<String>,
    trusted: Option<bool>,
}

fn inspect_extension_directory(
    directory: &Path,
    fallback_name: &str,
    scope: InstallScope,
    trust_map: &HashMap<String, String>,
) -> InspectedExtension {
    let manifest_path = directory.join("extension.toml");
    let manifest_text = match fs::read_to_string(&manifest_path) {
        Ok(text) => text,
        Err(error) => {
            return InspectedExtension {
                name: fallback_name.to_owned(),
                version: None,
                manifest_error: Some(error.to_string()),
                trusted: (scope == InstallScope::Project).then_some(false),
            };
        }
    };
    let parsed = match manifest::parse(&manifest_text) {
        Ok(parsed) => parsed,
        Err(error) => {
            return InspectedExtension {
                name: fallback_name.to_owned(),
                version: None,
                manifest_error: Some(error.to_string()),
                trusted: (scope == InstallScope::Project).then_some(false),
            };
        }
    };
    let trusted = (scope == InstallScope::Project).then(|| {
        let hash = match &parsed.entry {
            None => Some(source_hash(&manifest_text, "")),
            Some(entry) => fs::read_to_string(directory.join(entry))
                .ok()
                .map(|entry_source| source_hash(&manifest_text, &entry_source)),
        };
        hash.is_some_and(|hash| {
            trust_map
                .get(&parsed.name)
                .is_some_and(|stored| stored == &hash)
        })
    });
    InspectedExtension {
        name: parsed.name,
        version: Some(parsed.version),
        manifest_error: None,
        trusted,
    }
}

fn extension_subdirectories(root: &Path) -> Vec<PathBuf> {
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
