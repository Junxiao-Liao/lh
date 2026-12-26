use std::path::{Path, PathBuf};

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn short_path(path: &Path, workspace_root: &Path, home: &Path) -> String {
    if let Ok(inside) = path.strip_prefix(workspace_root) {
        return inside.display().to_string();
    }
    path.strip_prefix(home).map_or_else(
        |_| path.display().to_string(),
        |inside| Path::new("~").join(inside).display().to_string(),
    )
}
