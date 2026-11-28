use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use super::types::UpdateError;

pub fn resolve_target_executable() -> Result<PathBuf, UpdateError> {
    if let Some(override_path) = std::env::var_os("LH_UPDATE_TARGET_BIN")
        && !override_path.is_empty()
    {
        return Ok(PathBuf::from(override_path));
    }
    std::env::current_exe().map_err(|error| UpdateError::Replace(error.to_string()))
}

pub fn replace_executable(target: &Path, binary_bytes: &[u8]) -> Result<(), UpdateError> {
    let parent = target.parent().ok_or_else(|| {
        UpdateError::Replace(format!(
            "cannot determine parent directory for {}",
            target.display()
        ))
    })?;
    fs::create_dir_all(parent).map_err(|error| UpdateError::Replace(error.to_string()))?;

    let staged = parent.join(format!(".lh.update.{}.tmp", std::process::id()));
    let write_result = (|| -> Result<(), UpdateError> {
        let mut file =
            fs::File::create(&staged).map_err(|error| UpdateError::Replace(error.to_string()))?;
        file.write_all(binary_bytes)
            .map_err(|error| UpdateError::Replace(error.to_string()))?;
        file.sync_all()
            .map_err(|error| UpdateError::Replace(error.to_string()))?;
        set_executable_permissions(&staged)?;
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&staged);
        return Err(error);
    }

    swap_into_place(&staged, target)
}

pub fn remove_executable(target: &Path) -> Result<(), UpdateError> {
    if !target.exists() {
        return Err(UpdateError::Uninstall(format!(
            "binary does not exist at {}",
            target.display()
        )));
    }
    #[cfg(unix)]
    {
        fs::remove_file(target).map_err(|error| UpdateError::Uninstall(error.to_string()))
    }
    #[cfg(windows)]
    {
        if fs::remove_file(target).is_ok() {
            return Ok(());
        }
        let parent = target.parent().ok_or_else(|| {
            UpdateError::Uninstall(format!(
                "cannot determine parent directory for {}",
                target.display()
            ))
        })?;
        let displaced = parent.join(format!(".lh.uninstall.{}.old", std::process::id()));
        let _ = fs::remove_file(&displaced);
        fs::rename(target, &displaced)
            .map_err(|error| UpdateError::Uninstall(error.to_string()))?;
        let _ = std::process::Command::new("pwsh")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!(
                    "Start-Sleep -Milliseconds 500; Remove-Item -LiteralPath '{}' -Force -ErrorAction SilentlyContinue",
                    displaced.display().to_string().replace('\'', "''")
                ),
            ])
            .spawn();
        Ok(())
    }
}

pub fn remove_user_data_directory(directory: &Path) -> Result<bool, UpdateError> {
    if !directory.exists() {
        return Ok(false);
    }
    fs::remove_dir_all(directory).map_err(|error| {
        UpdateError::Uninstall(format!(
            "failed to remove user data directory {}: {error}",
            directory.display()
        ))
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
        UpdateError::Replace(format!(
            "cannot determine parent directory for {}",
            target.display()
        ))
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
