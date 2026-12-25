use std::{
    fs::{self, File, OpenOptions},
    io,
    path::Path,
};

use fs4::fs_std::FileExt;

use super::{roots::UserStateRoots, state_error::StateError};

pub(super) fn with_upgrade_lock<T>(
    roots: &UserStateRoots,
    action: impl FnOnce() -> Result<T, StateError>,
) -> Result<T, StateError> {
    let path = roots.state_upgrade_lock_file();
    let lock =
        lock_exclusively(&path).map_err(|source| StateError::LockUpgrade { path, source })?;
    let result = action();
    let _ = FileExt::unlock(&lock);
    result
}

fn lock_exclusively(path: &Path) -> io::Result<File> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    FileExt::lock_exclusive(&file)?;
    Ok(file)
}
