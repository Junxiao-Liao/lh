use std::{
    collections::HashMap,
    fs,
    path::{Component, Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

use crate::{
    extensions::{
        loader::source_hash,
        manifest::{self, Manifest, TrustStore},
    },
    project_state::{project_extensions_directory, user_extensions_directory},
    store::TimestampMs,
};

use super::{
    source::{parse_install_source, validate_extension_name},
    store::InstallStore,
    types::{
        GitSource, InstallError, InstallRecord, InstallScope, InstallSource, InstallSourceKind,
        ListedExtension,
    },
};

static NEXT_STAGING_ID: AtomicU64 = AtomicU64::new(0);

struct StagingGuard {
    path: PathBuf,
    armed: bool,
}

impl StagingGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for StagingGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

pub async fn install_extension(
    workspace_root: &Path,
    home: &Path,
    cwd: &Path,
    scope: InstallScope,
    raw_source: &str,
    store: &InstallStore,
    now: TimestampMs,
) -> Result<InstallRecord, InstallError> {
    let parsed = parse_install_source(raw_source)?;
    let target_root = scope_directory(workspace_root, home, scope);
    fs::create_dir_all(&target_root).map_err(|error| InstallError::Io {
        operation: "create extensions directory",
        path: target_root.clone(),
        detail: error.to_string(),
    })?;

    let serial = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
    let staging_path = target_root.join(format!(".staging-{}-{serial}", std::process::id()));
    let mut staging = StagingGuard::new(staging_path.clone());

    let (source_kind, source_spec, git_repo, git_ref, git_commit) = match parsed {
        InstallSource::Local(path) => {
            let resolved = if path.is_absolute() {
                path
            } else {
                cwd.join(path)
            };
            if !resolved.exists() {
                return Err(InstallError::SourceNotFound(resolved));
            }
            if !resolved.is_dir() {
                return Err(InstallError::NotADirectory(resolved));
            }
            let canonical = fs::canonicalize(&resolved).unwrap_or(resolved);
            copy_directory_snapshot(&canonical, &staging_path)?;
            (
                InstallSourceKind::Local,
                canonical.display().to_string(),
                None,
                None,
                None,
            )
        }
        InstallSource::Git(git) => {
            let staging_clone = staging_path.clone();
            let git_clone = git.clone();
            let commit = tokio::task::spawn_blocking(move || clone_git_snapshot(&git_clone, &staging_clone))
                .await
                .map_err(|error| InstallError::GitFailed {
                    command: "git clone".to_owned(),
                    detail: error.to_string(),
                })??;
            (
                InstallSourceKind::Git,
                raw_source.trim().to_owned(),
                Some(git.repo),
                git.git_ref,
                Some(commit),
            )
        }
    };

    let manifest = validate_staged_extension(&staging_path, scope)?;
    let name = validate_extension_name(&manifest.name)?;
    let target_directory = target_root.join(&name);
    if target_directory.exists() {
        return Err(InstallError::AlreadyInstalled { name, scope });
    }

    fs::rename(&staging_path, &target_directory).map_err(|error| InstallError::Io {
        operation: "install extension directory",
        path: target_directory.clone(),
        detail: error.to_string(),
    })?;
    staging.disarm();

    let record = InstallRecord {
        extension_name: name,
        scope,
        source_kind,
        source_spec,
        git_repo,
        git_ref,
        git_commit,
        installed_at_ms: now,
    };
    if let Err(error) = store.record(&record).await {
        let _ = fs::remove_dir_all(&target_directory);
        return Err(error);
    }
    Ok(record)
}

pub async fn list_extensions(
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

    let mut listed = Vec::new();
    for (scope, root, records) in [
        (InstallScope::User, user_extensions_directory(home), &user_records),
        (
            InstallScope::Project,
            project_extensions_directory(workspace_root),
            &project_records,
        ),
    ] {
        for directory in extension_subdirectories(&root) {
            let fallback_name = directory
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| directory.display().to_string());
            let manifest_path = directory.join("extension.toml");
            let (name, version, manifest_error, trusted) = match fs::read_to_string(&manifest_path) {
                Ok(manifest_text) => match manifest::parse(&manifest_text) {
                    Ok(parsed) => {
                        let trusted = if scope == InstallScope::Project {
                            let entry_path = directory.join(&parsed.entry);
                            let entry_trusted = fs::read_to_string(&entry_path)
                                .ok()
                                .map(|entry| {
                                    let hash = source_hash(&manifest_text, &entry);
                                    trust_map
                                        .get(&parsed.name)
                                        .is_some_and(|stored| stored == &hash)
                                })
                                .unwrap_or(false);
                            Some(entry_trusted)
                        } else {
                            None
                        };
                        (parsed.name, Some(parsed.version), None, trusted)
                    }
                    Err(error) => (
                        fallback_name.clone(),
                        None,
                        Some(error.to_string()),
                        (scope == InstallScope::Project).then_some(false),
                    ),
                },
                Err(error) => (
                    fallback_name.clone(),
                    None,
                    Some(error.to_string()),
                    (scope == InstallScope::Project).then_some(false),
                ),
            };
            let provenance = records
                .get(&name)
                .or_else(|| records.get(&fallback_name))
                .cloned();
            listed.push(ListedExtension {
                name,
                version,
                scope,
                directory,
                provenance,
                trusted,
                manifest_error,
            });
        }
    }
    listed.sort_by(|left, right| left.scope.cmp(&right.scope).then(left.name.cmp(&right.name)));
    Ok(listed)
}

pub async fn remove_extension(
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
            let trimmed = target.trim();
            let validated = validate_extension_name(trimmed).map_err(|_| {
                InstallError::NotInstalled {
                    target: trimmed.to_owned(),
                    scope,
                }
            })?;
            if !target_root.join(&validated).exists() {
                return Err(InstallError::NotInstalled {
                    target: trimmed.to_owned(),
                    scope,
                });
            }
            validated
        }
    };
    let directory = target_root.join(&name);
    if directory.exists() {
        fs::remove_dir_all(&directory).map_err(|error| InstallError::Io {
            operation: "remove extension directory",
            path: directory,
            detail: error.to_string(),
        })?;
    }
    store.remove(&name).await?;
    if scope == InstallScope::Project {
        trust_store.revoke(&name).await?;
    }
    Ok(name)
}

fn scope_directory(workspace_root: &Path, home: &Path, scope: InstallScope) -> PathBuf {
    match scope {
        InstallScope::User => user_extensions_directory(home),
        InstallScope::Project => project_extensions_directory(workspace_root),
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

fn validate_staged_extension(
    staging_path: &Path,
    scope: InstallScope,
) -> Result<Manifest, InstallError> {
    let manifest_path = staging_path.join("extension.toml");
    let text = fs::read_to_string(&manifest_path).map_err(|error| InstallError::InvalidManifest {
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
    validate_entry_path(staging_path, &manifest.name, &manifest.entry)?;
    Ok(manifest)
}

fn validate_entry_path(root: &Path, name: &str, entry: &str) -> Result<(), InstallError> {
    let relative = Path::new(entry);
    if relative.is_absolute()
        || relative
            .components()
            .any(|component| matches!(component, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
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

fn copy_directory_snapshot(source: &Path, destination: &Path) -> Result<(), InstallError> {
    fs::create_dir_all(destination).map_err(|error| InstallError::Io {
        operation: "create staging directory",
        path: destination.to_path_buf(),
        detail: error.to_string(),
    })?;
    let entries = fs::read_dir(source).map_err(|error| InstallError::Io {
        operation: "read extension source directory",
        path: source.to_path_buf(),
        detail: error.to_string(),
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| InstallError::Io {
            operation: "read extension source entry",
            path: source.to_path_buf(),
            detail: error.to_string(),
        })?;
        let file_name = entry.file_name();
        if file_name == ".git" {
            continue;
        }
        let source_path = entry.path();
        let metadata = fs::symlink_metadata(&source_path).map_err(|error| InstallError::Io {
            operation: "inspect extension source entry",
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
                operation: "copy extension file",
                path: destination_path,
                detail: error.to_string(),
            })?;
        }
    }
    Ok(())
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
            operation: "remove cloned git metadata",
            path: git_dir,
            detail: error.to_string(),
        })?;
    }
    Ok(commit)
}
