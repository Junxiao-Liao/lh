use rust_i18n::t;
use std::fs::{File, OpenOptions};
use std::path::PathBuf;
use std::time::Instant;

use fs4::fs_std::FileExt;

use super::policy::{LeasePolicy, jittered_delay};

#[derive(Debug)]
pub(crate) struct AccessLockGuard {
    file: Option<File>,
    path: PathBuf,
}

impl Drop for AccessLockGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        if let Some(file) = self.file.take() {
            let _ = file.unlock();
        }
    }
}

pub(crate) fn access_lock_path(db_path: &std::path::Path) -> PathBuf {
    let mut name = db_path.as_os_str().to_os_string();
    name.push(".access.lock");
    PathBuf::from(name)
}

pub(crate) async fn acquire_access_lock(
    db_path: &std::path::Path,
    policy: &LeasePolicy,
    deadline: Instant,
) -> Result<AccessLockGuard, std::io::Error> {
    let lock_path = access_lock_path(db_path);
    let mut delay = policy.lock_poll_min;
    loop {
        let attempt = {
            let lock_path = lock_path.clone();
            tokio::task::spawn_blocking(move || -> Result<File, std::io::Error> {
                let file = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .create(true)
                    .truncate(false)
                    .open(&lock_path)?;
                match file.try_lock_exclusive() {
                    Ok(true) => Ok(file),
                    Ok(false) => Err(std::io::Error::new(
                        std::io::ErrorKind::WouldBlock,
                        t!(crate::store::strings::LOCK_HELD).as_ref(),
                    )),
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => Err(error),
                    Err(error) => {
                        let raw = error.raw_os_error().unwrap_or_default();
                        if raw == 33 || raw == 32 {
                            Err(std::io::Error::new(std::io::ErrorKind::WouldBlock, error))
                        } else {
                            Err(error)
                        }
                    }
                }
            })
            .await
        };
        match attempt {
            Ok(Ok(file)) => {
                return Ok(AccessLockGuard {
                    file: Some(file),
                    path: lock_path,
                });
            }
            Ok(Err(error)) if error.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() + delay > deadline {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        t!(crate::store::strings::LOCK_TIMEOUT).as_ref(),
                    ));
                }
                tokio::time::sleep(jittered_delay(delay, policy.lock_poll_max)).await;
                delay = (delay * 2).min(policy.lock_poll_max);
            }
            Ok(Err(error)) => return Err(error),
            Err(join) => {
                return Err(std::io::Error::other(join));
            }
        }
    }
}
