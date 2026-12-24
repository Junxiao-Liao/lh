use std::{
    io,
    path::{Component, Path, PathBuf},
};

use crate::project_state::{
    canonicalize_clean, canonicalize_deepest_existing_ancestor, normalize_lexically,
    strip_windows_verbatim_prefix,
};

#[derive(Debug)]
pub(crate) struct PathError;

pub(crate) fn resolve(working_directory: &Path, raw: &str) -> Result<PathBuf, PathError> {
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
    let normalized = strip_windows_verbatim_prefix(&normalize_lexically(&joined));
    match canonicalize_clean(&normalized) {
        Ok(canonical) => Ok(canonical),
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            Ok(canonicalize_deepest_existing_ancestor(&normalized))
        }
        Err(_) => Err(PathError),
    }
}

pub(super) fn canonicalize_or_keep(path: &Path) -> PathBuf {
    canonicalize_deepest_existing_ancestor(path)
}
