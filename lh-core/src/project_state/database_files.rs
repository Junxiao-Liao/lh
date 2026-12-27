use std::path::{Path, PathBuf};

const WRITE_AHEAD_LOG_SUFFIX: &str = "-wal";
const OLDER_COORDINATION_SUFFIX: &str = "-tshm";
const SIDECAR_SUFFIXES: [&str; 3] = [WRITE_AHEAD_LOG_SUFFIX, "-shm", OLDER_COORDINATION_SUFFIX];
const USE_LOCK_SUFFIX: &str = ".lock";
const OPENING_LOCK_SUFFIX: &str = ".open.lock";
const OLDER_OPENING_LOCK_SUFFIX: &str = ".init.lock";

pub(crate) fn path_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

pub(crate) fn database_write_ahead_log(database: &Path) -> PathBuf {
    path_with_suffix(database, WRITE_AHEAD_LOG_SUFFIX)
}

pub(crate) fn older_database_coordination(database: &Path) -> PathBuf {
    path_with_suffix(database, OLDER_COORDINATION_SUFFIX)
}

pub(crate) fn database_sidecars(database: &Path) -> [PathBuf; 3] {
    SIDECAR_SUFFIXES.map(|suffix| path_with_suffix(database, suffix))
}

pub(crate) fn database_use_lock(database: &Path) -> PathBuf {
    path_with_suffix(database, USE_LOCK_SUFFIX)
}

pub(crate) fn database_opening_lock(database: &Path) -> PathBuf {
    path_with_suffix(database, OPENING_LOCK_SUFFIX)
}

pub(crate) fn older_database_opening_lock(database: &Path) -> PathBuf {
    path_with_suffix(database, OLDER_OPENING_LOCK_SUFFIX)
}
