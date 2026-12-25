use rust_i18n::t;
use std::{
    fs,
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;

use crate::{
    extensions::manifest::TrustStore,
    project_state::{
        move_dir_or_copy, project_extensions_directory, project_extensions_overrides_directory,
        user_extensions_directory, user_extensions_overrides_directory,
    },
    store::TimestampMs,
};

use super::{
    source::{parse_install_source, validate_extension_name},
    staging::{
        copy_directory_snapshot, create_extension_staging, rewrite_manifest_name, scope_directory,
        scope_overrides_directory, stage_source, validate_staged_extension,
    },
    store::InstallStore,
    types::{CopyResult, InstallError, InstallRecord, InstallScope},
};

pub(crate) struct InstallExtensionParams<'a> {
    pub workspace_root: &'a Path,
    pub home: &'a Path,
    pub cwd: &'a Path,
    pub scope: InstallScope,
    pub raw_source: &'a str,
    pub store: &'a InstallStore,
    pub now: TimestampMs,
    pub cancel: &'a CancellationToken,
}

pub(crate) async fn install_extension(
    params: InstallExtensionParams<'_>,
) -> Result<InstallRecord, InstallError> {
    let InstallExtensionParams {
        workspace_root,
        home,
        cwd,
        scope,
        raw_source,
        store,
        now,
        cancel,
    } = params;
    let parsed = parse_install_source(raw_source)?;
    let target_root = scope_directory(workspace_root, home, scope);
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

    let (_staging, staging_path) = create_extension_staging(home)?;

    let staged = stage_source(parsed, raw_source, cwd, &staging_path, cancel).await?;

    let validate_staging = staging_path.clone();
    let target_root_clone = target_root.clone();
    let (name, target_directory) = tokio::task::spawn_blocking(move || {
        let manifest = validate_staged_extension(&validate_staging, scope)?;
        let name = validate_extension_name(&manifest.name)?;
        let target_directory = target_root_clone.join(&name);
        if target_directory.exists() {
            return Err(InstallError::AlreadyInstalled { name, scope });
        }
        move_dir_or_copy(&validate_staging, &target_directory).map_err(|error| {
            InstallError::Io {
                operation: t!(crate::extensions::strings::INSTALL_OP_INSTALL_EXTENSION_DIRECTORY),
                path: target_directory.clone(),
                detail: error.to_string(),
            }
        })?;
        Ok((name, target_directory))
    })
    .await
    .map_err(|error| InstallError::Io {
        operation: t!(crate::extensions::strings::INSTALL_OP_INSTALL_EXTENSION_DIRECTORY),
        path: target_root,
        detail: error.to_string(),
    })??;
    drop(_staging);

    let record = InstallRecord {
        extension_name: name,
        scope,
        source_kind: staged.source_kind,
        source_spec: staged.source_spec,
        git_repo: staged.git_repo,
        git_ref: staged.git_ref,
        git_commit: staged.git_commit,
        installed_at_ms: now,
    };
    if let Err(error) = store.record(&record).await {
        let _ = tokio::task::spawn_blocking(move || fs::remove_dir_all(&target_directory)).await;
        return Err(error);
    }
    Ok(record)
}

pub(crate) async fn remove_extension(
    workspace_root: &Path,
    home: &Path,
    scope: InstallScope,
    target: &str,
    store: &InstallStore,
    trust_store: &TrustStore,
) -> Result<String, InstallError> {
    let target_root = scope_directory(workspace_root, home, scope);
    let record = store.find_by_name_or_source(target).await?;
    let name = match record {
        Some(record) => record.extension_name,
        None => {
            let trimmed = target.trim().to_owned();
            let validated =
                validate_extension_name(&trimmed).map_err(|_| InstallError::NotInstalled {
                    target: trimmed.clone(),
                    scope,
                })?;
            let candidate = target_root.join(&validated);
            let exists = tokio::task::spawn_blocking(move || candidate.exists())
                .await
                .map_err(|error| InstallError::Io {
                    operation: t!(crate::extensions::strings::INSTALL_OP_CHECK_EXTENSION_DIRECTORY),
                    path: target_root.clone(),
                    detail: error.to_string(),
                })?;
            if !exists {
                return Err(InstallError::NotInstalled {
                    target: trimmed,
                    scope,
                });
            }
            validated
        }
    };
    let directory = target_root.join(&name);
    let remove_dir = directory.clone();
    tokio::task::spawn_blocking(move || {
        if remove_dir.exists() {
            fs::remove_dir_all(&remove_dir).map_err(|error| InstallError::Io {
                operation: t!(crate::extensions::strings::INSTALL_OP_REMOVE_EXTENSION_DIRECTORY),
                path: remove_dir,
                detail: error.to_string(),
            })?;
        }
        Ok::<(), InstallError>(())
    })
    .await
    .map_err(|error| InstallError::Io {
        operation: t!(crate::extensions::strings::INSTALL_OP_REMOVE_EXTENSION_DIRECTORY),
        path: directory,
        detail: error.to_string(),
    })??;
    store.remove(&name).await?;
    if scope == InstallScope::Project {
        trust_store.revoke(&name).await?;
    }
    Ok(name)
}

pub(crate) fn copy_extension(
    workspace_root: &Path,
    home: &Path,
    scope: InstallScope,
    source_name: &str,
    as_name: Option<&str>,
) -> Result<CopyResult, InstallError> {
    let validated_source = validate_extension_name(source_name.trim())?;
    let source_dir = find_source_extension(workspace_root, home, scope, &validated_source)
        .ok_or_else(|| InstallError::ExtensionNotFound(validated_source.clone()))?;

    let is_override = as_name.is_none();
    let target_root = if is_override {
        scope_overrides_directory(workspace_root, home, scope)
    } else {
        scope_directory(workspace_root, home, scope)
    };
    fs::create_dir_all(&target_root).map_err(|error| InstallError::Io {
        operation: t!(crate::extensions::strings::INSTALL_OP_CREATE_TARGET_EXTENSIONS_DIRECTORY),
        path: target_root.clone(),
        detail: error.to_string(),
    })?;

    let (_staging, staging_path) = create_extension_staging(home)?;
    copy_directory_snapshot(&source_dir, &staging_path)?;

    let final_name = if let Some(raw_new_name) = as_name {
        let new_name = validate_extension_name(raw_new_name.trim())?;
        rewrite_manifest_name(&staging_path, &new_name)?;
        let manifest = validate_staged_extension(&staging_path, scope)?;
        validate_extension_name(&manifest.name)?
    } else {
        let manifest = validate_staged_extension(&staging_path, scope)?;
        validate_extension_name(&manifest.name)?
    };

    let target_directory = target_root.join(&final_name);
    if target_directory.exists() {
        return Err(if is_override {
            InstallError::OverrideAlreadyExists {
                name: final_name,
                scope,
            }
        } else {
            InstallError::AlreadyInstalled {
                name: final_name,
                scope,
            }
        });
    }

    move_dir_or_copy(&staging_path, &target_directory).map_err(|error| InstallError::Io {
        operation: t!(crate::extensions::strings::INSTALL_OP_CREATE_COPIED_EXTENSION_DIRECTORY),
        path: target_directory.clone(),
        detail: error.to_string(),
    })?;
    drop(_staging);

    Ok(CopyResult {
        name: final_name,
        source_name: validated_source,
        scope,
        directory: target_directory,
        is_override,
    })
}

fn find_source_extension(
    workspace_root: &Path,
    home: &Path,
    scope: InstallScope,
    name: &str,
) -> Option<PathBuf> {
    let candidates = match scope {
        InstallScope::User => vec![
            user_extensions_directory(home).join(name),
            user_extensions_overrides_directory(home).join(name),
        ],
        InstallScope::Project => vec![
            project_extensions_directory(workspace_root).join(name),
            project_extensions_overrides_directory(workspace_root).join(name),
            user_extensions_overrides_directory(home).join(name),
            user_extensions_directory(home).join(name),
        ],
    };
    candidates
        .into_iter()
        .find(|path| path.join("extension.toml").is_file())
}
