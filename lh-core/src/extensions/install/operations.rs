use std::{
    collections::HashMap,
    fs,
    path::{Component, Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use crate::{
    extensions::{
        capability::registration::Registration,
        loader::source_hash,
        lua::ExtensionRuntime,
        manifest::{self, Manifest, TrustStore},
    },
    project_state::{
        project_extensions_directory, project_extensions_overrides_directory,
        user_extensions_directory, user_extensions_overrides_directory,
    },
    store::TimestampMs,
};

use super::{
    diff::diff_directories,
    source::{parse_install_source, validate_extension_name},
    store::InstallStore,
    types::{
        CopyResult, GitSource, InstallError, InstallRecord, InstallScope, InstallSource,
        InstallSourceKind, ListedExtension, SyncEntry, VerifyReport,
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

    let staging_path = next_staging_path(&target_root);
    let mut staging = StagingGuard::new(staging_path.clone());

    let (source_kind, source_spec, git_repo, git_ref, git_commit) =
        stage_source(parsed, raw_source, cwd, &staging_path).await?;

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

    let layers = [
        (
            InstallScope::Project,
            true,
            "project override",
            project_extensions_overrides_directory(workspace_root),
            None,
        ),
        (
            InstallScope::Project,
            false,
            "project",
            project_extensions_directory(workspace_root),
            Some(&project_records),
        ),
        (
            InstallScope::User,
            true,
            "user override",
            user_extensions_overrides_directory(home),
            None,
        ),
        (
            InstallScope::User,
            false,
            "user",
            user_extensions_directory(home),
            Some(&user_records),
        ),
    ];

    let mut active_owner: HashMap<String, &'static str> = HashMap::new();
    let mut listed = Vec::new();
    for (scope, is_override, layer_label, root, records) in layers {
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
                            let hash = match &parsed.entry {
                                None => Some(source_hash(&manifest_text, "")),
                                Some(entry) => {
                                    let entry_path = directory.join(entry);
                                    fs::read_to_string(&entry_path)
                                        .ok()
                                        .map(|entry_source| source_hash(&manifest_text, &entry_source))
                                }
                            };
                            let entry_trusted = hash.is_some_and(|hash| {
                                trust_map
                                    .get(&parsed.name)
                                    .is_some_and(|stored| stored == &hash)
                            });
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
            let shadowed_by = if manifest_error.is_none() {
                if let Some(winner) = active_owner.get(&name) {
                    Some((*winner).to_owned())
                } else {
                    active_owner.insert(name.clone(), layer_label);
                    None
                }
            } else {
                None
            };
            let provenance = records.and_then(|map| {
                map.get(&name)
                    .or_else(|| map.get(&fallback_name))
                    .cloned()
            });
            listed.push(ListedExtension {
                name,
                version,
                scope,
                is_override,
                shadowed_by,
                directory,
                provenance,
                trusted,
                manifest_error,
            });
        }
    }
    listed.sort_by(|left, right| {
        left.scope
            .cmp(&right.scope)
            .then(left.is_override.cmp(&right.is_override).reverse())
            .then(left.name.cmp(&right.name))
    });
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

pub fn copy_extension(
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
        operation: "create target extensions directory",
        path: target_root.clone(),
        detail: error.to_string(),
    })?;

    let staging_path = next_staging_path(&target_root);
    let mut staging = StagingGuard::new(staging_path.clone());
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

    fs::rename(&staging_path, &target_directory).map_err(|error| InstallError::Io {
        operation: "create copied extension directory",
        path: target_directory.clone(),
        detail: error.to_string(),
    })?;
    staging.disarm();

    Ok(CopyResult {
        name: final_name,
        source_name: validated_source,
        scope,
        directory: target_directory,
        is_override,
    })
}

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
    fs::create_dir_all(&target_root).map_err(|error| InstallError::Io {
        operation: "create extensions directory",
        path: target_root.clone(),
        detail: error.to_string(),
    })?;

    let mut results = Vec::with_capacity(records.len());
    for record in records {
        let parsed = parse_install_source(&record.source_spec)?;
        let staging_path = next_staging_path(&target_root);
        let mut staging = StagingGuard::new(staging_path.clone());

        let (source_kind, source_spec, git_repo, git_ref, git_commit) =
            stage_source(parsed, &record.source_spec, workspace_root, &staging_path).await?;
        let manifest = validate_staged_extension(&staging_path, scope)?;
        let name = validate_extension_name(&manifest.name)?;
        let target_directory = target_root.join(&record.extension_name);

        let changed = match (&record.git_commit, &git_commit) {
            (Some(old), Some(new)) => old != new,
            _ => !target_directory.exists()
                || !diff_directories(&target_directory, &staging_path)?.is_empty(),
        };

        let backup_path = next_staging_path(&target_root);
        let had_existing = target_directory.exists();
        if had_existing {
            fs::rename(&target_directory, &backup_path).map_err(|error| InstallError::Io {
                operation: "backup existing extension before sync",
                path: target_directory.clone(),
                detail: error.to_string(),
            })?;
        }
        if let Err(error) = fs::rename(&staging_path, &target_directory) {
            if had_existing {
                let _ = fs::rename(&backup_path, &target_directory);
            }
            return Err(InstallError::Io {
                operation: "swap synced extension directory",
                path: target_directory,
                detail: error.to_string(),
            });
        }
        staging.disarm();
        if had_existing {
            let _ = fs::remove_dir_all(&backup_path);
        }

        let updated = InstallRecord {
            extension_name: record.extension_name.clone(),
            scope,
            source_kind,
            source_spec: source_spec.clone(),
            git_repo,
            git_ref,
            git_commit: git_commit.clone(),
            installed_at_ms: now,
        };
        store.record(&updated).await?;

        let has_override = overrides_root.join(&record.extension_name).is_dir()
            || overrides_root.join(&name).is_dir();
        results.push(SyncEntry {
            name: record.extension_name,
            scope,
            source_spec,
            previous_commit: record.git_commit,
            current_commit: git_commit,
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
    if !override_dir.is_dir() {
        return Err(InstallError::OverrideNotFound {
            name: validated,
            scope,
        });
    }
    fs::remove_dir_all(&override_dir).map_err(|error| InstallError::Io {
        operation: "remove extension override directory",
        path: override_dir,
        detail: error.to_string(),
    })?;
    if scope == InstallScope::Project {
        trust_store.revoke(&validated).await?;
    }
    Ok(validated)
}

pub fn locate_extension(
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

pub async fn verify_extension_directory(
    directory: &Path,
    is_project: bool,
) -> Result<VerifyReport, InstallError> {
    if !directory.exists() {
        return Err(InstallError::SourceNotFound(directory.to_path_buf()));
    }
    if !directory.is_dir() {
        return Err(InstallError::NotADirectory(directory.to_path_buf()));
    }
    let scope = if is_project {
        InstallScope::Project
    } else {
        InstallScope::User
    };
    let manifest = validate_staged_extension(directory, scope)?;
    let mut tools = Vec::new();
    let mut commands = Vec::new();
    let mut hooks = Vec::new();
    let mut catalog_readers = Vec::new();
    if let Some(entry) = &manifest.entry {
        let entry_path = directory.join(entry);
        let entry_source = fs::read_to_string(&entry_path).map_err(|error| InstallError::Io {
            operation: "read extension entry for verification",
            path: entry_path.clone(),
            detail: error.to_string(),
        })?;
        let chunk_name = format!("@{}", entry_path.display());
        let (_runtime, registrations) = ExtensionRuntime::load_named(
            &chunk_name,
            &entry_source,
            manifest.kinds.clone(),
            manifest.primitives.clone(),
            !manifest.config_keys.is_empty(),
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .map_err(|error| InstallError::VerifyFailed {
            name: manifest.name.clone(),
            detail: error.to_string(),
        })?;

        for registration in registrations {
            match registration {
                Registration::Tool(tool) => {
                    tools.push(format!("{} (role={})", tool.name, tool.role.as_str()));
                }
                Registration::Command(command) => commands.push(command.name),
                Registration::Hook(hook) => hooks.push(hook.hook.as_str().to_owned()),
                Registration::CatalogReader(reader) => catalog_readers.push(reader.name),
            }
        }
    }

    Ok(VerifyReport {
        name: manifest.name,
        version: manifest.version,
        directory: directory.to_path_buf(),
        primitives: manifest
            .primitives
            .iter()
            .map(|p| p.as_str().to_owned())
            .collect(),
        kinds: manifest
            .kinds
            .iter()
            .map(|k| k.as_str().to_owned())
            .collect(),
        tools,
        commands,
        hooks,
        catalog_readers,
        provider_id: manifest.provider.map(|p| p.id),
        config_keys: manifest.config_keys.into_iter().map(|k| k.name).collect(),
        secrets: manifest.secrets.into_iter().map(|s| s.name).collect(),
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

fn rewrite_manifest_name(directory: &Path, new_name: &str) -> Result<(), InstallError> {
    let manifest_path = directory.join("extension.toml");
    let text = fs::read_to_string(&manifest_path).map_err(|error| InstallError::InvalidManifest {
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
    fs::write(&manifest_path, updated).map_err(|error| InstallError::Io {
        operation: "update copied extension manifest name",
        path: manifest_path,
        detail: error.to_string(),
    })
}

async fn stage_source(
    parsed: InstallSource,
    raw_source: &str,
    cwd: &Path,
    staging_path: &Path,
) -> Result<
    (
        InstallSourceKind,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    ),
    InstallError,
> {
    match parsed {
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
            copy_directory_snapshot(&canonical, staging_path)?;
            Ok((
                InstallSourceKind::Local,
                canonical.display().to_string(),
                None,
                None,
                None,
            ))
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
            Ok((
                InstallSourceKind::Git,
                raw_source.trim().to_owned(),
                Some(git.repo),
                git.git_ref,
                Some(commit),
            ))
        }
    }
}

fn next_staging_path(root: &Path) -> PathBuf {
    let serial = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
    root.join(format!(".staging-{}-{serial}", std::process::id()))
}

pub fn scope_directory(workspace_root: &Path, home: &Path, scope: InstallScope) -> PathBuf {
    match scope {
        InstallScope::User => user_extensions_directory(home),
        InstallScope::Project => project_extensions_directory(workspace_root),
    }
}

pub fn scope_overrides_directory(
    workspace_root: &Path,
    home: &Path,
    scope: InstallScope,
) -> PathBuf {
    match scope {
        InstallScope::User => user_extensions_overrides_directory(home),
        InstallScope::Project => project_extensions_overrides_directory(workspace_root),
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
    if let Some(entry) = &manifest.entry {
        validate_entry_path(staging_path, &manifest.name, entry)?;
    }
    Ok(manifest)
}

fn validate_entry_path(root: &Path, name: &str, entry: &str) -> Result<(), InstallError> {
    let relative = Path::new(entry);
    if relative.is_absolute()
        || relative
            .components()
            .any(|component| {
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
