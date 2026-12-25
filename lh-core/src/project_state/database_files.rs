use std::path::{Path, PathBuf};

const SIDECAR_SUFFIXES: [&str; 3] = ["-wal", "-shm", "-tshm"];

pub(crate) fn path_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

pub(crate) fn database_sidecars(database: &Path) -> [PathBuf; 3] {
    SIDECAR_SUFFIXES.map(|suffix| path_with_suffix(database, suffix))
}
