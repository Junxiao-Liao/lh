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
        StagingDirectory, move_dir_or_copy, project_extensions_directory,
        project_extensions_overrides_directory, user_extensions_directory,
        user_extensions_overrides_directory, user_staging_directory,
    },
};

use super::source_files::list_source_files;
use super::types::{
    GitSource, InstallError, InstallRecord, InstallScope, InstallSource, InstallSourceKind,
};
use rust_i18n::t;
use tokio_util::sync::CancellationToken;

const MANIFEST_FILE: &str = "extension.toml";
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

#[derive(Clone)]
pub(super) struct StagedSource {
    pub(super) source_kind: InstallSourceKind,
    pub(super) source_spec: String,
    pub(super) git_repo: Option<String>,
    pub(super) git_ref: Option<String>,
    pub(super) git_commit: Option<String>,
    pub(super) left_out_links: Vec<PathBuf>,
}

impl StagedSource {
    pub(super) fn is_same_source(&self, installed: &InstallRecord) -> bool {
        match (&self.git_repo, &installed.git_repo) {
            (Some(staged), Some(installed)) => staged == installed,
            (None, None) => self.source_spec == installed.source_spec,
            _ => false,
        }
    }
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
    left_out_links: &[PathBuf],
    scope: InstallScope,
) -> Result<Manifest, InstallError> {
    let refuse_left_out = |needed: &str| {
        left_out_links
            .iter()
            .find(|link| Path::new(needed).starts_with(link))
            .map_or(Ok(()), |link| {
                Err(InstallError::SymlinkForbidden(link.clone()))
            })
    };
    refuse_left_out(MANIFEST_FILE)?;
    let manifest_path = staging_path.join(MANIFEST_FILE);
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
        refuse_left_out(entry)?;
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
    let missing = || InstallError::EntryMissing {
        name: name.to_owned(),
        path: full.clone(),
    };
    let location = fs::canonicalize(&full).map_err(|_| missing())?;
    let root = fs::canonicalize(root).map_err(|_| missing())?;
    if !location.starts_with(root) {
        return Err(InstallError::SymlinkForbidden(relative.to_path_buf()));
    }
    if !location.is_file() {
        return Err(missing());
    }
    Ok(())
}

pub(super) fn rewrite_manifest_name(directory: &Path, new_name: &str) -> Result<(), InstallError> {
    let manifest_path = directory.join(MANIFEST_FILE);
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
) -> Result<Vec<PathBuf>, InstallError> {
    let listed = list_source_files(source)?;
    create_staging_directory(destination)?;
    for directory in &listed.directories {
        create_staging_directory(&destination.join(directory))?;
    }
    for file in &listed.files {
        let copy = destination.join(&file.relative);
        fs::copy(&file.location, &copy).map_err(|error| InstallError::Io {
            operation: t!(crate::extensions::strings::INSTALL_OP_COPY_EXTENSION_FILE),
            path: copy,
            detail: error.to_string(),
        })?;
    }
    Ok(listed.left_out_links)
}

fn create_staging_directory(directory: &Path) -> Result<(), InstallError> {
    fs::create_dir_all(directory).map_err(|error| InstallError::Io {
        operation: t!(crate::extensions::strings::INSTALL_OP_CREATE_STAGING_DIRECTORY),
        path: directory.to_path_buf(),
        detail: error.to_string(),
    })
}

pub(super) fn replace_extension_directory(
    staging: &Path,
    target: &Path,
    backup: &Path,
) -> Result<(), InstallError> {
    let had_existing = target.exists();
    if had_existing {
        fs::rename(target, backup).map_err(|error| InstallError::Io {
            operation: t!(crate::extensions::strings::INSTALL_OP_BACKUP_BEFORE_SYNC),
            path: target.to_path_buf(),
            detail: error.to_string(),
        })?;
    }
    if let Err(error) = move_dir_or_copy(staging, target) {
        if had_existing {
            let _ = fs::rename(backup, target);
        }
        return Err(InstallError::Io {
            operation: t!(crate::extensions::strings::INSTALL_OP_SWAP_SYNCED_DIRECTORY),
            path: target.to_path_buf(),
            detail: error.to_string(),
        });
    }
    if had_existing {
        let _ = fs::remove_dir_all(backup);
    }
    Ok(())
}

pub(super) async fn stage_source(
    parsed: InstallSource,
    raw_source: &str,
    cwd: &Path,
    staging_path: &Path,
    git_may_ask: bool,
    cancel: &CancellationToken,
) -> Result<StagedSource, InstallError> {
    let staged = copy_or_clone_source(parsed, raw_source, cwd, staging_path, git_may_ask).await;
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
    git_may_ask: bool,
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
            let (canonical, left_out_links) = tokio::task::spawn_blocking(move || {
                if !resolved.exists() {
                    return Err(InstallError::SourceNotFound(resolved));
                }
                if !resolved.is_dir() {
                    return Err(InstallError::NotADirectory(resolved));
                }
                let canonical = fs::canonicalize(&resolved).unwrap_or(resolved);
                let left_out_links = copy_directory_snapshot(&canonical, &staging_clone)?;
                Ok((canonical, left_out_links))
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
                left_out_links,
            })
        }
        InstallSource::Git(git) => {
            let staging_clone = staging_path.to_path_buf();
            let git_clone = git.clone();
            let (commit, left_out_links) = tokio::task::spawn_blocking(move || {
                let checkout = staging_clone.with_extension("checkout");
                let commit = clone_git_snapshot(&git_clone, &checkout, git_may_ask)?;
                let left_out_links = copy_directory_snapshot(&checkout, &staging_clone)?;
                Ok::<_, InstallError>((commit, left_out_links))
            })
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
                left_out_links,
            })
        }
    }
}

fn clone_git_snapshot(
    git: &GitSource,
    checkout: &Path,
    git_may_ask: bool,
) -> Result<String, InstallError> {
    run_git(
        git_command(git_may_ask)
            .args([
                "-c",
                "core.fsmonitor=false",
                "clone",
                "--no-recurse-submodules",
                "--",
                &git.repo,
            ])
            .arg(checkout),
        &format!("git clone {}", git.repo),
    )?;

    if let Some(git_ref) = &git.git_ref {
        run_git(
            git_command(false)
                .arg("-C")
                .arg(checkout)
                .args(["checkout", "--quiet", git_ref]),
            &format!("git checkout {git_ref}"),
        )?;
    }
    run_git(
        git_command(false)
            .arg("-C")
            .arg(checkout)
            .args(["rev-parse", "HEAD"]),
        "git rev-parse HEAD",
    )
}

fn git_command(may_ask: bool) -> Command {
    let mut command = Command::new("git");
    command.args(["-c", "core.hooksPath=/dev/null"]);
    if !may_ask {
        command.env("GIT_TERMINAL_PROMPT", "0");
    }
    command
}

fn run_git(command: &mut Command, shown_command: &str) -> Result<String, InstallError> {
    let failure = |detail: String| InstallError::GitFailed {
        command: shown_command.to_owned(),
        detail,
    };
    let output = command
        .output()
        .map_err(|error| failure(error.to_string()))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(failure(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ))
    }
}
