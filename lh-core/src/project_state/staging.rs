use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use fs4::fs_std::FileExt;

const STAGING_LOCK_FILE: &str = ".lock";
const ORPHAN_STAGING_MAX_AGE: Duration = Duration::from_secs(60 * 60);

pub struct StagingDirectory {
    path: PathBuf,
    lock: Option<File>,
    armed: bool,
}

impl StagingDirectory {
    pub fn create(cache_staging_root: &Path) -> io::Result<Self> {
        fs::create_dir_all(cache_staging_root)?;
        let path = cache_staging_root.join(format!(
            "{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&path)?;
        let lock_path = path.join(STAGING_LOCK_FILE);
        let lock_result = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .and_then(|file| {
                file.try_lock_exclusive()?;
                Ok(file)
            });
        match lock_result {
            Ok(file) => Ok(Self {
                path,
                lock: Some(file),
                armed: true,
            }),
            Err(error) => {
                let _ = fs::remove_dir_all(&path);
                Err(error)
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for StagingDirectory {
    fn drop(&mut self) {
        if let Some(file) = self.lock.take() {
            let _ = file.unlock();
        }
        if self.armed {
            let _ = fs::remove_dir_all(&self.path);
        } else {
            let _ = fs::remove_file(self.path.join(STAGING_LOCK_FILE));
        }
    }
}

pub fn sweep_stale_staging(cache_staging_root: &Path) -> u64 {
    stale_staging_directories(cache_staging_root)
        .iter()
        .map(|path| (path, directory_bytes(path)))
        .filter(|(path, _)| fs::remove_dir_all(path).is_ok())
        .map(|(_, bytes)| bytes)
        .fold(0, u64::saturating_add)
}

pub(crate) fn stale_staging_bytes(cache_staging_root: &Path) -> u64 {
    stale_staging_directories(cache_staging_root)
        .iter()
        .map(|path| directory_bytes(path))
        .fold(0, u64::saturating_add)
}

fn stale_staging_directories(cache_staging_root: &Path) -> Vec<PathBuf> {
    fs::read_dir(cache_staging_root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| is_stale_staging_directory(path))
        .collect()
}

fn is_stale_staging_directory(path: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    if !metadata.is_dir() {
        return false;
    }
    let lock_path = path.join(STAGING_LOCK_FILE);
    if !lock_path.is_file() {
        return metadata
            .modified()
            .ok()
            .and_then(|modified| SystemTime::now().duration_since(modified).ok())
            .is_some_and(|age| age >= ORPHAN_STAGING_MAX_AGE);
    }
    let Ok(file) = OpenOptions::new().read(true).write(true).open(&lock_path) else {
        return false;
    };
    let unlocked = matches!(file.try_lock_exclusive(), Ok(true));
    if unlocked {
        let _ = file.unlock();
    }
    unlocked
}

pub fn move_file_or_copy(source: &Path, destination: &Path) -> io::Result<()> {
    if let Some(parent) = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    match fs::rename(source, destination) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            let temp = temp_sibling(destination);
            let copy_result = fs::copy(source, &temp).and_then(|_| fs::rename(&temp, destination));
            if copy_result.is_err() {
                let _ = fs::remove_file(&temp);
                return copy_result;
            }
            let _ = fs::remove_file(source);
            Ok(())
        }
        Err(error) => Err(error),
    }
}

pub fn move_dir_or_copy(source: &Path, destination: &Path) -> io::Result<()> {
    if let Some(parent) = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    match fs::rename(source, destination) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            let temp = temp_sibling(destination);
            let copy_result =
                copy_dir_no_symlinks(source, &temp).and_then(|()| fs::rename(&temp, destination));
            if copy_result.is_err() {
                let _ = fs::remove_dir_all(&temp);
                return copy_result;
            }
            let _ = fs::remove_dir_all(source);
            Ok(())
        }
        Err(error) => Err(error),
    }
}

pub(super) fn temp_sibling(destination: &Path) -> PathBuf {
    let file_name = destination.file_name().map_or_else(
        || "item".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    destination.with_file_name(format!(
        ".{file_name}.lh-tmp-{}",
        uuid::Uuid::new_v4().simple()
    ))
}

fn copy_dir_no_symlinks(source: &Path, destination: &Path) -> io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let source_path = entry.path();
        let metadata = fs::symlink_metadata(&source_path)?;
        if metadata.file_type().is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                source_path.display().to_string(),
            ));
        }
        let target_path = destination.join(entry.file_name());
        if metadata.is_dir() {
            copy_dir_no_symlinks(&source_path, &target_path)?;
        } else if metadata.is_file() {
            fs::copy(&source_path, &target_path)?;
        }
    }
    Ok(())
}

fn directory_bytes(path: &Path) -> u64 {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return 0;
    };
    if metadata.is_file() {
        return metadata.len();
    }
    if !metadata.is_dir() {
        return 0;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total: u64 = 0;
    for entry in entries.flatten() {
        total = total.saturating_add(directory_bytes(&entry.path()));
    }
    total
}
