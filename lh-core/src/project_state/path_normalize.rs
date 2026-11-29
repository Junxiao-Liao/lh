use std::{
    io,
    path::{Path, PathBuf},
};

pub fn strip_windows_verbatim_prefix(path: PathBuf) -> PathBuf {
    dunce::simplified(&path).to_path_buf()
}

pub fn canonicalize_clean(path: &Path) -> io::Result<PathBuf> {
    dunce::canonicalize(path)
}
