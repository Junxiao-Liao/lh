use std::{
    fs::{self, File},
    io::{self, ErrorKind},
    path::Path,
};

use crate::project_state::older_database_coordination;

use super::DatabaseError;

pub(super) fn forget_older_coordination(database: &Path) -> Result<(), DatabaseError> {
    match is_used_by_an_older_version(database) {
        Ok(false) => Ok(()),
        Ok(true) => Err(DatabaseError::OlderVersionIsRunning {
            path: database.to_path_buf(),
        }),
        Err(source) => Err(DatabaseError::Lock {
            path: older_database_coordination(database),
            source,
        }),
    }
}

fn is_used_by_an_older_version(database: &Path) -> io::Result<bool> {
    let coordination = older_database_coordination(database);
    let file = match File::options().read(true).write(true).open(&coordination) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    if is_locked(&file)? {
        return Ok(true);
    }
    drop(file);
    match fs::remove_file(coordination) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(false),
    }
}

#[cfg(unix)]
fn is_locked(coordination: &File) -> io::Result<bool> {
    use rustix::fs::{FlockOperation, fcntl_lock};

    match fcntl_lock(coordination, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(false),
        Err(error) => match error.kind() {
            ErrorKind::WouldBlock | ErrorKind::PermissionDenied => Ok(true),
            _ => Err(error.into()),
        },
    }
}

#[cfg(not(unix))]
fn is_locked(coordination: &File) -> io::Result<bool> {
    match coordination.try_lock() {
        Ok(()) => Ok(false),
        Err(fs::TryLockError::WouldBlock) => Ok(true),
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}
