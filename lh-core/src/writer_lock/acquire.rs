use std::fs::{File, OpenOptions, TryLockError};

use rust_i18n::t;

use super::{
    error::LockError,
    lock_plan::WriterLock,
    strings::{OPERATION_LOCK, OPERATION_OPEN_LOCK},
};

pub struct OwnerGuard {
    #[expect(dead_code)]
    file: File,
}

impl WriterLock {
    pub fn try_acquire(&self) -> Result<OwnerGuard, LockError> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&self.lock_file)
            .map_err(|source| LockError::Io {
                path: self.lock_file.clone(),
                operation: t!(OPERATION_OPEN_LOCK).to_string(),
                source,
            })?;
        match file.try_lock() {
            Ok(()) => Ok(OwnerGuard { file }),
            Err(TryLockError::WouldBlock) => Err(LockError::Busy {
                path: self.lock_file.clone(),
            }),
            Err(TryLockError::Error(source)) => Err(LockError::Io {
                path: self.lock_file.clone(),
                operation: t!(OPERATION_LOCK).to_string(),
                source,
            }),
        }
    }
}

impl OwnerGuard {
    pub fn release(self) {}
}

impl Drop for OwnerGuard {
    fn drop(&mut self) {
        // Dropping the handle is the only release path; the operating system
        // also releases the lock when the owning process dies.
    }
}
