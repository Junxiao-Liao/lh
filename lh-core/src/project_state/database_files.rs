use std::path::{Path, PathBuf};

const WRITE_AHEAD_LOG_SUFFIX: &str = "-wal";
const SIDECAR_SUFFIXES: [&str; 3] = [WRITE_AHEAD_LOG_SUFFIX, "-shm", "-tshm"];

pub(crate) fn path_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

pub(crate) fn database_write_ahead_log(database: &Path) -> PathBuf {
    path_with_suffix(database, WRITE_AHEAD_LOG_SUFFIX)
}

pub(crate) fn database_sidecars(database: &Path) -> [PathBuf; 3] {
    SIDECAR_SUFFIXES.map(|suffix| path_with_suffix(database, suffix))
}
