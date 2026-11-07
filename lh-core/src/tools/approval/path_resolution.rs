use std::{
    fs, io,
    path::{Path, PathBuf},
};

use super::path_scope::normalize_lexically;

#[derive(Debug)]
pub struct PathError;

pub fn resolve(working_directory: &Path, raw: &str) -> Result<PathBuf, PathError> {
    let raw_path = Path::new(raw);
    let joined = if raw_path.is_absolute() {
        raw_path.to_path_buf()
    } else {
        working_directory.join(raw_path)
    };
    let normalized = normalize_lexically(&joined);
    match fs::canonicalize(&normalized) {
        Ok(canonical) => Ok(canonical),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(normalized),
        Err(_) => Err(PathError),
    }
}

pub fn canonicalize_or_keep(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| normalize_lexically(path))
}
