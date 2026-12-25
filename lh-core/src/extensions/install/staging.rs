use std::{
    fs,
    path::{Component, Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use crate::{
    extensions::manifest::{self, Manifest},
    project_state::{
        StagingDirectory, project_extensions_directory, project_extensions_overrides_directory,
        user_extensions_directory, user_extensions_overrides_directory, user_staging_directory,
    },
};

use super::types::{GitSource, InstallError, InstallScope, InstallSource, InstallSourceKind};
use rust_i18n::t;
use tokio_util::sync::CancellationToken;

const INTERRUPT_ARRIVAL_TIME: Duration = Duration::from_millis(200);

static NEXT_BACKUP_ID: AtomicU64 = AtomicU64::new(0);

pub(super) fn create_extension_staging(
    home: &Path,
) -> Result<(StagingDirectory, PathBuf), InstallError> {
    let staging_root = user_staging_directory(home);
    let guard = StagingDirectory::create(&staging_root).map_err(|error| InstallError::Io {
        operation: t!(crate::extensions::strings::INSTALL_OP_CREATE_STAGING_DIRECTORY),
        path: staging_root,
        detail: error.to_string(),
    })?;
    let payload = guard.path().join("payload");
    Ok((guard, payload))
}

pub(super) fn next_backup_path(root: &Path) -> PathBuf {
    let serial = NEXT_BACKUP_ID.fetch_add(1, Ordering::Relaxed);
    root.join(format!(".backup-{}-{serial}", std::process::id()))
}

pub(super) struct StagedSource {
    pub(super) source_kind: InstallSourceKind,
    pub(super) source_spec: String,
    pub(super) git_repo: Option<String>,
    pub(super) git_ref: Option<String>,
    pub(super) git_commit: Option<String>,
}

pub(crate) fn scope_directory(workspace_root: &Path, home: &Path, scope: InstallScope) -> PathBuf {
    match scope {
        InstallScope::User => user_extensions_directory(home),
        InstallScope::Project => project_extensions_directory(workspace_root),
    }
}

pub(super) fn scope_overrides_directory(
    workspace_root: &Path,
    home: &Path,
    scope: InstallScope,
) -> PathBuf {
    match scope {
        InstallScope::User => user_extensions_overrides_directory(home),
        InstallScope::Project => project_extensions_overrides_directory(workspace_root),
    }
}

pub(super) fn validate_staged_extension(
    staging_path: &Path,
    scope: InstallScope,
) -> Result<Manifest, InstallError> {
    let manifest_path = staging_path.join("extension.toml");
    let text =
        fs::read_to_string(&manifest_path).map_err(|error| InstallError::InvalidManifest {
            path: manifest_path.clone(),
            detail: error.to_string(),
        })?;
    let manifest = manifest::parse(&text).map_err(|error| InstallError::InvalidManifest {
        path: manifest_path,
        detail: error.to_string(),
    })?;
    if scope == InstallScope::Project && manifest.provider.is_some() {
        return Err(InstallError::ProjectProviderForbidden {
            name: manifest.name,
        });
    }
    if let Some(entry) = &manifest.entry {
        validate_entry_path(staging_path, &manifest.name, entry)?;
    }
    Ok(manifest)
}

fn validate_entry_path(root: &Path, name: &str, entry: &str) -> Result<(), InstallError> {
    let relative = Path::new(entry);
    if relative.is_absolute()
        || relative.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(InstallError::EntryEscapesDirectory {
            name: name.to_owned(),
            entry: entry.to_owned(),
        });
    }
    let full = root.join(relative);
    let metadata = fs::symlink_metadata(&full).map_err(|_| InstallError::EntryMissing {
        name: name.to_owned(),
        path: full.clone(),
    })?;
    if metadata.file_type().is_symlink() {
        return Err(InstallError::SymlinkForbidden(full));
    }
    if !metadata.is_file() {
        return Err(InstallError::EntryMissing {
            name: name.to_owned(),
            path: full,
        });
    }
    Ok(())
}

pub(super) fn rewrite_manifest_name(directory: &Path, new_name: &str) -> Result<(), InstallError> {
    let manifest_path = directory.join("extension.toml");
    let text =
        fs::read_to_string(&manifest_path).map_err(|error| InstallError::InvalidManifest {
            path: manifest_path.clone(),
            detail: error.to_string(),
        })?;
    let mut in_header = true;
    let mut replaced = false;
    let mut lines = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_header = false;
        }
        if in_header
            && !replaced
            && let Some(rest) = trimmed.strip_prefix("name")
            && rest.trim_start().starts_with('=')
        {
            lines.push(format!("name = \"{new_name}\""));
            replaced = true;
            continue;
        }
        lines.push(line.to_owned());
    }
    let updated = if replaced {
        let mut joined = lines.join("\n");
        if text.ends_with('\n') {
            joined.push('\n');
        }
        joined
    } else {
        let mut table: toml::Table =
            toml::from_str(&text).map_err(|error| InstallError::InvalidManifest {
                path: manifest_path.clone(),
                detail: error.to_string(),
            })?;
        table.insert("name".to_owned(), toml::Value::String(new_name.to_owned()));
        toml::to_string_pretty(&table).map_err(|error| InstallError::InvalidManifest {
            path: manifest_path.clone(),
            detail: error.to_string(),
        })?
    };
    crate::project_state::write_atomic(&manifest_path, updated.as_bytes()).map_err(|error| {
        InstallError::Io {
            operation: t!(crate::extensions::strings::INSTALL_OP_UPDATE_MANIFEST_NAME),
            path: manifest_path,
            detail: error.to_string(),
        }
    })
}

pub(super) fn copy_directory_snapshot(
    source: &Path,
    destination: &Path,
) -> Result<(), InstallError> {
    fs::create_dir_all(destination).map_err(|error| InstallError::Io {
        operation: t!(crate::extensions::strings::INSTALL_OP_CREATE_STAGING_DIRECTORY),
        path: destination.to_path_buf(),
        detail: error.to_string(),
    })?;
    let entries = fs::read_dir(source).map_err(|error| InstallError::Io {
        operation: t!(crate::extensions::strings::INSTALL_OP_READ_SOURCE_DIRECTORY),
        path: source.to_path_buf(),
        detail: error.to_string(),
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| InstallError::Io {
            operation: t!(crate::extensions::strings::INSTALL_OP_READ_SOURCE_ENTRY),
            path: source.to_path_buf(),
            detail: error.to_string(),
        })?;
        let file_name = entry.file_name();
        if file_name == ".git" {
            continue;
        }
        let source_path = entry.path();
        let metadata = fs::symlink_metadata(&source_path).map_err(|error| InstallError::Io {
            operation: t!(crate::extensions::strings::INSTALL_OP_INSPECT_SOURCE_ENTRY),
            path: source_path.clone(),
            detail: error.to_string(),
        })?;
        if metadata.file_type().is_symlink() {
            return Err(InstallError::SymlinkForbidden(source_path));
        }
        let destination_path = destination.join(&file_name);
        if metadata.is_dir() {
            copy_directory_snapshot(&source_path, &destination_path)?;
        } else if metadata.is_file() {
            fs::copy(&source_path, &destination_path).map_err(|error| InstallError::Io {
                operation: t!(crate::extensions::strings::INSTALL_OP_COPY_EXTENSION_FILE),
                path: destination_path,
                detail: error.to_string(),
            })?;
        }
    }
    Ok(())
}

pub(super) async fn stage_source(
    parsed: InstallSource,
    raw_source: &str,
    cwd: &Path,
    staging_path: &Path,
    cancel: &CancellationToken,
) -> Result<StagedSource, InstallError> {
    let staged = copy_or_clone_source(parsed, raw_source, cwd, staging_path).await;
    if matches!(staged, Err(InstallError::GitFailed { .. })) {
        let _ = tokio::time::timeout(INTERRUPT_ARRIVAL_TIME, cancel.cancelled()).await;
    }
    if cancel.is_cancelled() {
        return Err(InstallError::Interrupted);
    }
    staged
}

async fn copy_or_clone_source(
    parsed: InstallSource,
    raw_source: &str,
    cwd: &Path,
    staging_path: &Path,
) -> Result<StagedSource, InstallError> {
    match parsed {
        InstallSource::Local(path) => {
            let resolved = if path.is_absolute() {
                path
            } else {
                cwd.join(path)
            };
            let staging_clone = staging_path.to_path_buf();
            let err_path = resolved.clone();
            let canonical = tokio::task::spawn_blocking(move || {
                if !resolved.exists() {
                    return Err(InstallError::SourceNotFound(resolved));
                }
                if !resolved.is_dir() {
                    return Err(InstallError::NotADirectory(resolved));
                }
                let canonical = fs::canonicalize(&resolved).unwrap_or(resolved);
                copy_directory_snapshot(&canonical, &staging_clone)?;
                Ok(canonical)
            })
            .await
            .map_err(|error| InstallError::Io {
                operation: t!(crate::extensions::strings::INSTALL_OP_STAGE_LOCAL_SOURCE),
                path: err_path,
                detail: error.to_string(),
            })??;
            Ok(StagedSource {
                source_kind: InstallSourceKind::Local,
                source_spec: canonical.display().to_string(),
                git_repo: None,
                git_ref: None,
                git_commit: None,
            })
        }
        InstallSource::Git(git) => {
            let staging_clone = staging_path.to_path_buf();
            let git_clone = git.clone();
            let commit =
                tokio::task::spawn_blocking(move || clone_git_snapshot(&git_clone, &staging_clone))
                    .await
                    .map_err(|error| InstallError::GitFailed {
                        command: "git clone".to_owned(),
                        detail: error.to_string(),
                    })??;
            Ok(StagedSource {
                source_kind: InstallSourceKind::Git,
                source_spec: raw_source.trim().to_owned(),
                git_repo: Some(git.repo),
                git_ref: git.git_ref,
                git_commit: Some(commit),
            })
        }
    }
}

fn clone_git_snapshot(git: &GitSource, destination: &Path) -> Result<String, InstallError> {
    let output = Command::new("git")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "clone",
            "--no-recurse-submodules",
            "--",
            &git.repo,
        ])
        .arg(destination)
        .output()
        .map_err(|error| InstallError::GitFailed {
            command: format!("git clone {}", git.repo),
            detail: error.to_string(),
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(InstallError::GitFailed {
            command: format!("git clone {}", git.repo),
            detail: stderr,
        });
    }

    if let Some(git_ref) = &git.git_ref {
        let checkout = Command::new("git")
            .env("GIT_TERMINAL_PROMPT", "0")
            .arg("-C")
            .arg(destination)
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "checkout",
                "--quiet",
                git_ref,
            ])
            .output()
            .map_err(|error| InstallError::GitFailed {
                command: format!("git checkout {git_ref}"),
                detail: error.to_string(),
            })?;
        if !checkout.status.success() {
            let stderr = String::from_utf8_lossy(&checkout.stderr).trim().to_owned();
            return Err(InstallError::GitFailed {
                command: format!("git checkout {git_ref}"),
                detail: stderr,
            });
        }
    }

    let rev_parse = Command::new("git")
        .env("GIT_TERMINAL_PROMPT", "0")
        .arg("-C")
        .arg(destination)
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|error| InstallError::GitFailed {
            command: "git rev-parse HEAD".to_owned(),
            detail: error.to_string(),
        })?;
    if !rev_parse.status.success() {
        let stderr = String::from_utf8_lossy(&rev_parse.stderr).trim().to_owned();
        return Err(InstallError::GitFailed {
            command: "git rev-parse HEAD".to_owned(),
            detail: stderr,
        });
    }
    let commit = String::from_utf8_lossy(&rev_parse.stdout).trim().to_owned();

    let git_dir = destination.join(".git");
    if git_dir.exists() {
        fs::remove_dir_all(&git_dir).map_err(|error| InstallError::Io {
            operation: t!(crate::extensions::strings::INSTALL_OP_REMOVE_GIT_METADATA),
            path: git_dir,
            detail: error.to_string(),
        })?;
    }
    Ok(commit)
}
