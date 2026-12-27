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
        Ok(lock_at(&path, File::try_lock)?.map(|file| Self { path, file }))
    }

    pub(crate) async fn acquire_before(path: PathBuf, deadline: Instant) -> io::Result<Self> {
        retry_before(deadline, || Self::try_acquire(path.clone())).await
    }

    pub(crate) fn is_held(path: &Path) -> bool {
        if !path.is_file() {
            return false;
        }
        let Ok(file) = OpenOptions::new().read(true).write(true).open(path) else {
            return true;
        };
        let acquired = file.try_lock().is_ok();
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

pub(crate) async fn share_lock_before(path: &Path, deadline: Instant) -> io::Result<File> {
    retry_before(deadline, || lock_at(path, File::try_lock_shared)).await
}

async fn retry_before<Lock>(
    deadline: Instant,
    attempt: impl Fn() -> io::Result<Option<Lock>>,
) -> io::Result<Lock> {
    let mut delay = SHORTEST_RETRY_DELAY;
    loop {
        if let Some(lock) = attempt()? {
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

fn lock_at(
    path: &Path,
    try_lock: impl Fn(&File) -> Result<(), TryLockError>,
) -> io::Result<Option<File>> {
    for _ in 0..REPLACED_FILE_ATTEMPTS {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        match try_lock(&file) {
            Ok(()) if is_still_at(&file, path) => return Ok(Some(file)),
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
    Ok(None)
}

fn is_still_at(file: &File, path: &Path) -> bool {
    let locked = file.try_clone().and_then(Handle::from_file);
    let current = Handle::from_path(path);
    matches!((locked, current), (Ok(locked), Ok(current)) if locked == current)
}

fn with_jitter(delay: Duration) -> Duration {
    delay.mul_f64(0.5 + rand::random::<f64>() / 2.0)
}
