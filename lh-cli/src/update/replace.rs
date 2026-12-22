use std::{
    fs,
    path::{Path, PathBuf},
};

use rust_i18n::t;

use super::{
    strings::{ERR_BINARY_MISSING, ERR_NO_PARENT, ERR_REMOVE_DATA_FAILED},
    types::UpdateError,
};

pub fn resolve_target_executable() -> Result<PathBuf, UpdateError> {
    if let Some(override_path) = std::env::var_os("LH_UPDATE_TARGET_BIN")
        && !override_path.is_empty()
    {
        return Ok(PathBuf::from(override_path));
    }
    std::env::current_exe().map_err(|error| UpdateError::Replace(error.to_string()))
}

pub fn replace_executable_from_staged(target: &Path, staged: &Path) -> Result<(), UpdateError> {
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

pub fn remove_executable(target: &Path) -> Result<(), UpdateError> {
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

pub fn remove_user_data_directory(directory: &Path) -> Result<bool, UpdateError> {
    if !directory.exists() {
        return Ok(false);
    }
    fs::remove_dir_all(directory).map_err(|error| {
        UpdateError::Uninstall(
            t!(
                ERR_REMOVE_DATA_FAILED,
                path = directory.display().to_string(),
                error = error.to_string()
            )
            .to_string(),
        )
    })?;
    Ok(true)
}

pub fn directory_size_bytes(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return file_allocated_bytes(&meta);
    }
    if !meta.is_dir() {
        return 0;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| directory_size_bytes(&entry.path()))
        .fold(0u64, u64::saturating_add)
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
    if let Err(error) = fs::rename(staged, target) {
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
    if let Err(error) = fs::rename(staged, target) {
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
