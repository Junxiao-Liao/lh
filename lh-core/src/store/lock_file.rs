use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use rust_i18n::t;
use same_file::Handle;

use super::strings::LOCK_TIMEOUT;

const REPLACED_FILE_ATTEMPTS: usize = 16;
const SHORTEST_RETRY_DELAY: Duration = Duration::from_millis(2);
const LONGEST_RETRY_DELAY: Duration = Duration::from_millis(25);

#[derive(Debug)]
pub(crate) struct LockFile {
    path: PathBuf,
    file: File,
}

impl LockFile {
    pub(crate) fn try_acquire(path: PathBuf) -> io::Result<Option<Self>> {
        for _ in 0..REPLACED_FILE_ATTEMPTS {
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
                return Ok(Some(Self { path, file }));
            }
        }
        Ok(None)
    }

    pub(crate) async fn acquire_before(path: PathBuf, deadline: Instant) -> io::Result<Self> {
        let mut delay = SHORTEST_RETRY_DELAY;
        loop {
            if let Some(lock) = Self::try_acquire(path.clone())? {
                return Ok(lock);
            }
            if Instant::now() + delay > deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    t!(LOCK_TIMEOUT).as_ref(),
                ));
            }
            tokio::time::sleep(with_jitter(delay)).await;
            delay = (delay * 2).min(LONGEST_RETRY_DELAY);
        }
    }

    pub(crate) fn is_held(path: &Path) -> bool {
        if !path.is_file() {
            return false;
        }
        let Ok(file) = OpenOptions::new().read(true).write(true).open(path) else {
            return true;
        };
        let acquired = matches!(try_lock(&file), Ok(true));
        if acquired {
            let _ = file.unlock();
        }
        !acquired
    }
}

impl Drop for LockFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        let _ = self.file.unlock();
    }
}

fn try_lock(file: &File) -> io::Result<bool> {
    match file.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

fn is_still_at(file: &File, path: &Path) -> bool {
    let locked = file.try_clone().and_then(Handle::from_file);
    let current = Handle::from_path(path);
    matches!((locked, current), (Ok(locked), Ok(current)) if locked == current)
}

fn with_jitter(delay: Duration) -> Duration {
    delay.mul_f64(0.5 + rand::random::<f64>() / 2.0)
}
