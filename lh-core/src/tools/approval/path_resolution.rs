use std::{
    ffi::OsString,
    io,
    path::{Component, Path, PathBuf},
};

use crate::project_state::{canonicalize_clean, strip_windows_verbatim_prefix};

use super::path_scope::normalize_lexically;

#[derive(Debug)]
pub struct PathError;

pub fn resolve(working_directory: &Path, raw: &str) -> Result<PathBuf, PathError> {
    let raw_path = Path::new(raw);
    if !raw_path.is_absolute()
        && raw_path
            .components()
            .any(|component| matches!(component, Component::Prefix(_)))
    {
        return Err(PathError);
    }
    let joined = if raw_path.is_absolute() {
        raw_path.to_path_buf()
    } else {
        working_directory.join(raw_path)
    };
    let normalized = strip_windows_verbatim_prefix(normalize_lexically(&joined));
    match canonicalize_clean(&normalized) {
        Ok(canonical) => Ok(canonical),
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            Ok(canonicalize_existing_ancestor(&normalized))
        }
        Err(_) => Err(PathError),
    }
}

pub fn canonicalize_or_keep(path: &Path) -> PathBuf {
    let clean = strip_windows_verbatim_prefix(normalize_lexically(path));
    canonicalize_clean(&clean).unwrap_or_else(|_| canonicalize_existing_ancestor(&clean))
}

fn canonicalize_existing_ancestor(path: &Path) -> PathBuf {
    let mut tail: Vec<OsString> = Vec::new();
    let mut current = path.to_path_buf();
    loop {
        if let Ok(canonical) = canonicalize_clean(&current) {
            let mut resolved = canonical;
            for segment in tail.iter().rev() {
                resolved.push(segment);
            }
            return resolved;
        }
        let Some(name) = current.file_name().map(|name| name.to_os_string()) else {
            return path.to_path_buf();
        };
        tail.push(name);
        if !current.pop() {
            return path.to_path_buf();
        }
    }
}
