use rust_i18n::t;
use std::{
    fs,
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;

use crate::{
    extensions::manifest::TrustStore,
    project_state::{move_dir_or_copy, project_extensions_directory, user_extensions_directory},
    store::TimestampMs,
};

use super::{
    diff::diff_directories,
    source::{parse_install_source, validate_extension_name},
    staging::{
        create_extension_staging, next_backup_path, scope_directory, scope_overrides_directory,
        stage_source, validate_staged_extension,
    },
    store::InstallStore,
    types::{InstallError, InstallRecord, InstallScope, SyncEntry},
};

pub(crate) struct SyncExtensionsParams<'a> {
    pub workspace_root: &'a Path,
    pub home: &'a Path,
    pub scope: InstallScope,
    pub target_name: Option<&'a str>,
    pub store: &'a InstallStore,
    pub now: TimestampMs,
    pub cancel: &'a CancellationToken,
}

pub(crate) async fn sync_extensions(
    params: SyncExtensionsParams<'_>,
) -> Result<Vec<SyncEntry>, InstallError> {
    let records = match params.target_name {
        Some(target) => {
            let Some(record) = params.store.find_by_name_or_source(target).await? else {
                return Err(InstallError::NoProvenance {
                    name: target.trim().to_owned(),
                    scope: params.scope,
                });
            };
            vec![record]
        }
        None => params.store.list().await?,
    };

    let target_root = scope_directory(params.workspace_root, params.home, params.scope);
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
        results.push(sync_installed_extension(&params, record, &target_root).await?);
    }
    Ok(results)
}

async fn sync_installed_extension(
    params: &SyncExtensionsParams<'_>,
    record: InstallRecord,
    target_root: &Path,
) -> Result<SyncEntry, InstallError> {
    let scope = params.scope;
    let parsed = parse_install_source(&record.source_spec)?;
    let (_staging, staging_path) = create_extension_staging(params.home)?;

    let staged = stage_source(
        parsed,
        &record.source_spec,
        params.workspace_root,
        &staging_path,
        params.cancel,
    )
    .await?;

    let swap_spec = SyncSwapSpec {
        staging: staging_path.clone(),
        target_directory: target_root.join(&record.extension_name),
        backup_path: next_backup_path(target_root),
        overrides_root: scope_overrides_directory(params.workspace_root, params.home, scope),
        record_name: record.extension_name.clone(),
        scope,
        old_commit: record.git_commit.clone(),
        new_commit: staged.git_commit.clone(),
    };
    let err_target = swap_spec.target_directory.clone();
    let (changed, has_override) = tokio::task::spawn_blocking(move || apply_staged_sync(swap_spec))
        .await
        .map_err(|error| InstallError::Io {
            operation: t!(crate::extensions::strings::INSTALL_OP_SWAP_SYNCED_DIRECTORY),
            path: err_target,
            detail: error.to_string(),
        })??;
    drop(_staging);

    let updated = InstallRecord {
        extension_name: record.extension_name.clone(),
        scope,
        source_kind: staged.source_kind,
        source_spec: staged.source_spec.clone(),
        git_repo: staged.git_repo,
        git_ref: staged.git_ref,
        git_commit: staged.git_commit.clone(),
        installed_at_ms: params.now,
    };
    params.store.record(&updated).await?;

    Ok(SyncEntry {
        name: record.extension_name,
        scope,
        source_spec: staged.source_spec,
        previous_commit: record.git_commit,
        current_commit: staged.git_commit,
        has_override,
        changed,
    })
}

struct SyncSwapSpec {
    staging: PathBuf,
    target_directory: PathBuf,
    backup_path: PathBuf,
    overrides_root: PathBuf,
    record_name: String,
    scope: InstallScope,
    old_commit: Option<String>,
    new_commit: Option<String>,
}

fn apply_staged_sync(spec: SyncSwapSpec) -> Result<(bool, bool), InstallError> {
    let manifest = validate_staged_extension(&spec.staging, spec.scope)?;
    let name = validate_extension_name(&manifest.name)?;

    let changed = match (&spec.old_commit, &spec.new_commit) {
        (Some(old), Some(new)) => old != new,
        _ => {
            !spec.target_directory.exists()
                || !diff_directories(&spec.target_directory, &spec.staging)?.is_empty()
        }
    };

    let had_existing = spec.target_directory.exists();
    if had_existing {
        fs::rename(&spec.target_directory, &spec.backup_path).map_err(|error| {
            InstallError::Io {
                operation: t!(crate::extensions::strings::INSTALL_OP_BACKUP_BEFORE_SYNC),
                path: spec.target_directory.clone(),
                detail: error.to_string(),
            }
        })?;
    }
    if let Err(error) = move_dir_or_copy(&spec.staging, &spec.target_directory) {
        if had_existing {
            let _ = fs::rename(&spec.backup_path, &spec.target_directory);
        }
        return Err(InstallError::Io {
            operation: t!(crate::extensions::strings::INSTALL_OP_SWAP_SYNCED_DIRECTORY),
            path: spec.target_directory,
            detail: error.to_string(),
        });
    }
    if had_existing {
        let _ = fs::remove_dir_all(&spec.backup_path);
    }

    let has_override = spec.overrides_root.join(&spec.record_name).is_dir()
        || spec.overrides_root.join(&name).is_dir();
    Ok((changed, has_override))
}

pub(crate) fn diff_extension(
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

pub(crate) async fn revert_extension(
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
