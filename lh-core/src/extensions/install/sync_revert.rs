use rust_i18n::t;
use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{
    extensions::manifest::TrustStore,
    project_state::{project_extensions_directory, user_extensions_directory},
    store::TimestampMs,
};

use super::{
    diff::diff_directories,
    source::{parse_install_source, validate_extension_name},
    staging::{
        StagingGuard, next_staging_path, scope_directory, scope_overrides_directory, stage_source,
        validate_staged_extension,
    },
    store::InstallStore,
    types::{InstallError, InstallRecord, InstallScope, SyncEntry},
};

pub async fn sync_extensions(
    workspace_root: &Path,
    home: &Path,
    scope: InstallScope,
    target_name: Option<&str>,
    store: &InstallStore,
    now: TimestampMs,
) -> Result<Vec<SyncEntry>, InstallError> {
    let records = match target_name {
        Some(target) => {
            let Some(record) = store.find_by_name_or_source(target).await? else {
                return Err(InstallError::NoProvenance {
                    name: target.trim().to_owned(),
                    scope,
                });
            };
            vec![record]
        }
        None => store.list().await?,
    };

    let target_root = scope_directory(workspace_root, home, scope);
    let overrides_root = scope_overrides_directory(workspace_root, home, scope);
    let create_root = target_root.clone();
    tokio::task::spawn_blocking(move || {
        fs::create_dir_all(&create_root).map_err(|error| InstallError::Io {
            operation: t!(crate::extensions::strings::INSTALL_OP_CREATE_EXTENSIONS_DIRECTORY),
            path: create_root,
            detail: error.to_string(),
        })
    })
    .await
    .map_err(|error| InstallError::Io {
        operation: t!(crate::extensions::strings::INSTALL_OP_CREATE_EXTENSIONS_DIRECTORY),
        path: target_root.clone(),
        detail: error.to_string(),
    })??;

    let mut results = Vec::with_capacity(records.len());
    for record in records {
        let parsed = parse_install_source(&record.source_spec)?;
        let staging_path = next_staging_path(&target_root);
        let mut staging = StagingGuard::new(staging_path.clone());

        let staged =
            stage_source(parsed, &record.source_spec, workspace_root, &staging_path).await?;

        let validate_staging = staging_path.clone();
        let target_directory = target_root.join(&record.extension_name);
        let backup_path = next_staging_path(&target_root);
        let overrides_root_clone = overrides_root.clone();
        let record_name = record.extension_name.clone();
        let old_commit = record.git_commit.clone();
        let new_commit = staged.git_commit.clone();
        let err_target = target_directory.clone();
        let (changed, has_override) = tokio::task::spawn_blocking(move || {
            let manifest = validate_staged_extension(&validate_staging, scope)?;
            let name = validate_extension_name(&manifest.name)?;

            let changed = match (&old_commit, &new_commit) {
                (Some(old), Some(new)) => old != new,
                _ => {
                    !target_directory.exists()
                        || !diff_directories(&target_directory, &validate_staging)?.is_empty()
                }
            };

            let had_existing = target_directory.exists();
            if had_existing {
                fs::rename(&target_directory, &backup_path).map_err(|error| InstallError::Io {
                    operation: t!(crate::extensions::strings::INSTALL_OP_BACKUP_BEFORE_SYNC),
                    path: target_directory.clone(),
                    detail: error.to_string(),
                })?;
            }
            if let Err(error) = fs::rename(&validate_staging, &target_directory) {
                if had_existing {
                    let _ = fs::rename(&backup_path, &target_directory);
                }
                return Err(InstallError::Io {
                    operation: t!(crate::extensions::strings::INSTALL_OP_SWAP_SYNCED_DIRECTORY),
                    path: target_directory,
                    detail: error.to_string(),
                });
            }
            if had_existing {
                let _ = fs::remove_dir_all(&backup_path);
            }

            let has_override = overrides_root_clone.join(&record_name).is_dir()
                || overrides_root_clone.join(&name).is_dir();
            Ok::<(bool, bool), InstallError>((changed, has_override))
        })
        .await
        .map_err(|error| InstallError::Io {
            operation: t!(crate::extensions::strings::INSTALL_OP_SWAP_SYNCED_DIRECTORY),
            path: err_target,
            detail: error.to_string(),
        })??;
        staging.disarm();

        let updated = InstallRecord {
            extension_name: record.extension_name.clone(),
            scope,
            source_kind: staged.source_kind,
            source_spec: staged.source_spec.clone(),
            git_repo: staged.git_repo,
            git_ref: staged.git_ref,
            git_commit: staged.git_commit.clone(),
            installed_at_ms: now,
        };
        store.record(&updated).await?;

        results.push(SyncEntry {
            name: record.extension_name,
            scope,
            source_spec: staged.source_spec,
            previous_commit: record.git_commit,
            current_commit: staged.git_commit,
            has_override,
            changed,
        });
    }
    Ok(results)
}

pub fn diff_extension(
    workspace_root: &Path,
    home: &Path,
    scope: InstallScope,
    name: &str,
) -> Result<String, InstallError> {
    let validated = validate_extension_name(name.trim())?;
    let override_dir = scope_overrides_directory(workspace_root, home, scope).join(&validated);
    if !override_dir.is_dir() {
        return Err(InstallError::OverrideNotFound {
            name: validated,
            scope,
        });
    }
    let base_dir = find_base_for_override(workspace_root, home, scope, &validated)
        .ok_or_else(|| InstallError::ExtensionNotFound(validated.clone()))?;
    diff_directories(&base_dir, &override_dir)
}

pub async fn revert_extension(
    workspace_root: &Path,
    home: &Path,
    scope: InstallScope,
    name: &str,
    trust_store: &TrustStore,
) -> Result<String, InstallError> {
    let validated = validate_extension_name(name.trim())?;
    let override_dir = scope_overrides_directory(workspace_root, home, scope).join(&validated);
    let remove_dir = override_dir.clone();
    let validated_clone = validated.clone();
    tokio::task::spawn_blocking(move || {
        if !remove_dir.is_dir() {
            return Err(InstallError::OverrideNotFound {
                name: validated_clone,
                scope,
            });
        }
        fs::remove_dir_all(&remove_dir).map_err(|error| InstallError::Io {
            operation: t!(crate::extensions::strings::INSTALL_OP_REMOVE_OVERRIDE_DIRECTORY),
            path: remove_dir,
            detail: error.to_string(),
        })
    })
    .await
    .map_err(|error| InstallError::Io {
        operation: t!(crate::extensions::strings::INSTALL_OP_REMOVE_OVERRIDE_DIRECTORY),
        path: override_dir,
        detail: error.to_string(),
    })??;
    if scope == InstallScope::Project {
        trust_store.revoke(&validated).await?;
    }
    Ok(validated)
}

fn find_base_for_override(
    workspace_root: &Path,
    home: &Path,
    scope: InstallScope,
    name: &str,
) -> Option<PathBuf> {
    let candidates = match scope {
        InstallScope::User => vec![user_extensions_directory(home).join(name)],
        InstallScope::Project => vec![
            project_extensions_directory(workspace_root).join(name),
            user_extensions_directory(home).join(name),
        ],
    };
    candidates.into_iter().find(|path| path.is_dir())
}
