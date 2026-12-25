use std::{
    fs,
    path::{Path, PathBuf},
};

use rust_i18n::t;

use super::{
    strings::{ERR_BINARY_MISSING, ERR_NO_PARENT, ERR_REMOVE_DATA_FAILED},
    types::UpdateError,
};

pub(super) fn resolve_target_executable() -> Result<PathBuf, UpdateError> {
    if let Some(override_path) = std::env::var_os("LH_UPDATE_TARGET_BIN")
        && !override_path.is_empty()
    {
        return Ok(PathBuf::from(override_path));
    }
    std::env::current_exe().map_err(|error| UpdateError::Replace(error.to_string()))
}

pub(super) fn replace_executable_from_staged(
    target: &Path,
    staged: &Path,
) -> Result<(), UpdateError> {
    let parent = target.parent().ok_or_else(|| {
        UpdateError::Replace(t!(ERR_NO_PARENT, path = target.display().to_string()).to_string())
    })?;
    fs::create_dir_all(parent).map_err(|error| UpdateError::Replace(error.to_string()))?;
    if let Err(error) = set_executable_permissions(staged) {
        let _ = fs::remove_file(staged);
        return Err(error);
    }
    if is_current_executable(target) {
        let result = self_replace::self_replace(staged)
            .map_err(|error| UpdateError::Replace(error.to_string()));
        let _ = fs::remove_file(staged);
        return result;
    }
    swap_into_place(staged, target)
}

pub(super) fn remove_executable(target: &Path) -> Result<(), UpdateError> {
    if !target.exists() {
        return Err(UpdateError::Uninstall(
            t!(ERR_BINARY_MISSING, path = target.display().to_string()).to_string(),
        ));
    }
    if is_current_executable(target) {
        return self_replace::self_delete()
            .map_err(|error| UpdateError::Uninstall(error.to_string()));
    }
    fs::remove_file(target).map_err(|error| UpdateError::Uninstall(error.to_string()))
}

fn is_current_executable(target: &Path) -> bool {
    let Ok(current) = std::env::current_exe().and_then(fs::canonicalize) else {
        return false;
    };
    let Ok(canonical_target) = fs::canonicalize(target) else {
        return false;
    };
    canonical_target == current
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct DirectoryStats {
    pub files: u64,
    pub bytes: u64,
}

pub(super) fn directory_stats(paths: &[&Path]) -> DirectoryStats {
    let mut stats = DirectoryStats::default();
    for path in unique_paths(paths) {
        accumulate_stats(path, &mut stats);
    }
    stats
}

pub(super) fn remove_directories_with_progress(
    directories: &[&Path],
    on_progress: &mut dyn FnMut(DirectoryStats) -> Result<(), UpdateError>,
) -> Result<bool, UpdateError> {
    let mut removed = DirectoryStats::default();
    let mut removed_any = false;
    for directory in unique_paths(directories) {
        if fs::symlink_metadata(directory).is_err() {
            continue;
        }
        remove_tree(directory, directory, &mut removed, on_progress)?;
        removed_any = true;
    }
    Ok(removed_any)
}

pub(super) fn directory_size_bytes(path: &Path) -> u64 {
    let mut stats = DirectoryStats::default();
    accumulate_stats(path, &mut stats);
    stats.bytes
}

fn unique_paths<'a>(paths: &[&'a Path]) -> Vec<&'a Path> {
    let mut unique = Vec::new();
    for &path in paths {
        if !unique.contains(&path) {
            unique.push(path);
        }
    }
    unique
}

fn accumulate_stats(path: &Path, stats: &mut DirectoryStats) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_symlink() {
        stats.files = stats.files.saturating_add(1);
        return;
    }
    if meta.is_file() {
        stats.files = stats.files.saturating_add(1);
        stats.bytes = stats.bytes.saturating_add(file_allocated_bytes(&meta));
        return;
    }
    if !meta.is_dir() {
        stats.files = stats.files.saturating_add(1);
        return;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        accumulate_stats(&entry.path(), stats);
    }
}

fn remove_tree(
    root: &Path,
    path: &Path,
    removed: &mut DirectoryStats,
    on_progress: &mut dyn FnMut(DirectoryStats) -> Result<(), UpdateError>,
) -> Result<(), UpdateError> {
    let meta = fs::symlink_metadata(path).map_err(|error| remove_data_error(root, &error))?;
    if meta.file_type().is_symlink() {
        fs::remove_file(path)
            .or_else(|_| fs::remove_dir(path))
            .map_err(|error| remove_data_error(root, &error))?;
        removed.files = removed.files.saturating_add(1);
        on_progress(*removed)?;
        return Ok(());
    }
    if meta.is_file() {
        let bytes = file_allocated_bytes(&meta);
        fs::remove_file(path).map_err(|error| remove_data_error(root, &error))?;
        removed.files = removed.files.saturating_add(1);
        removed.bytes = removed.bytes.saturating_add(bytes);
        on_progress(*removed)?;
        return Ok(());
    }
    if meta.is_dir() {
        let entries = fs::read_dir(path).map_err(|error| remove_data_error(root, &error))?;
        for entry in entries {
            let entry = entry.map_err(|error| remove_data_error(root, &error))?;
            remove_tree(root, &entry.path(), removed, on_progress)?;
        }
        fs::remove_dir(path).map_err(|error| remove_data_error(root, &error))?;
        return Ok(());
    }
    fs::remove_file(path).map_err(|error| remove_data_error(root, &error))?;
    removed.files = removed.files.saturating_add(1);
    on_progress(*removed)
}

fn remove_data_error(directory: &Path, error: &std::io::Error) -> UpdateError {
    UpdateError::Uninstall(
        t!(
            ERR_REMOVE_DATA_FAILED,
            path = directory.display().to_string(),
            error = error.to_string()
        )
        .to_string(),
    )
}

#[cfg(unix)]
fn file_allocated_bytes(meta: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;

    meta.blocks().saturating_mul(512)
}

#[cfg(not(unix))]
fn file_allocated_bytes(meta: &fs::Metadata) -> u64 {
    meta.len()
}

#[cfg(unix)]
fn set_executable_permissions(path: &Path) -> Result<(), UpdateError> {
    use std::os::unix::fs::PermissionsExt;

    let permissions = fs::Permissions::from_mode(0o755);
    fs::set_permissions(path, permissions).map_err(|error| UpdateError::Replace(error.to_string()))
}

#[cfg(not(unix))]
fn set_executable_permissions(_path: &Path) -> Result<(), UpdateError> {
    Ok(())
}

#[cfg(unix)]
fn swap_into_place(staged: &Path, target: &Path) -> Result<(), UpdateError> {
    if let Err(error) = lh_core::api::project_state::move_file_or_copy(staged, target) {
        let _ = fs::remove_file(staged);
        return Err(UpdateError::Replace(error.to_string()));
    }
    Ok(())
}

#[cfg(windows)]
fn swap_into_place(staged: &Path, target: &Path) -> Result<(), UpdateError> {
    let parent = target.parent().ok_or_else(|| {
        UpdateError::Replace(t!(ERR_NO_PARENT, path = target.display().to_string()).to_string())
    })?;
    let backup = parent.join(format!(".lh.old.{}", std::process::id()));
    let _ = fs::remove_file(&backup);
    let had_existing = target.exists();
    if had_existing && let Err(error) = fs::rename(target, &backup) {
        let _ = fs::remove_file(staged);
        return Err(UpdateError::Replace(error.to_string()));
    }
    if let Err(error) = lh_core::api::project_state::move_file_or_copy(staged, target) {
        let _ = fs::remove_file(staged);
        if had_existing {
            let _ = fs::rename(&backup, target);
        }
        return Err(UpdateError::Replace(error.to_string()));
    }
    if had_existing {
        let _ = fs::remove_file(&backup);
    }
    Ok(())
}
