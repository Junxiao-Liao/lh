use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
};

use fs4::fs_std::FileExt;
use same_file::Handle;

const REPLACED_LOCK_FILE_ATTEMPTS: usize = 16;

#[derive(Debug)]
pub(crate) struct DatabaseUseLock {
    path: PathBuf,
    file: Option<File>,
}

impl DatabaseUseLock {
    pub(crate) fn path_for(database: &Path) -> PathBuf {
        let mut name = database.as_os_str().to_os_string();
        name.push(".lock");
        PathBuf::from(name)
    }

    pub(crate) fn try_acquire(database: &Path) -> io::Result<Option<Self>> {
        let path = Self::path_for(database);
        for _ in 0..REPLACED_LOCK_FILE_ATTEMPTS {
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&path)?;
            if !try_lock(&file)? {
                return Ok(None);
            }
            if is_still_at(&file, &path) {
                return Ok(Some(Self {
                    path,
                    file: Some(file),
                }));
            }
        }
        Ok(None)
    }
}

impl Drop for DatabaseUseLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        if let Some(file) = self.file.take() {
            let _ = file.unlock();
        }
    }
}

fn try_lock(file: &File) -> io::Result<bool> {
    match file.try_lock_exclusive() {
        Err(error)
            if error.kind() == io::ErrorKind::WouldBlock
                || matches!(error.raw_os_error(), Some(32 | 33)) =>
        {
            Ok(false)
        }
        result => result,
    }
}

fn is_still_at(file: &File, path: &Path) -> bool {
    let locked = file.try_clone().and_then(Handle::from_file);
    let current = Handle::from_path(path);
    matches!((locked, current), (Ok(locked), Ok(current)) if locked == current)
}
