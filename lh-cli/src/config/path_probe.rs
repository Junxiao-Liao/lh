use std::{
    env, fs,
    path::{Path, PathBuf},
};

pub fn find_in_path(command: &str) -> Option<String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return None;
    }

    if trimmed.contains('/') || trimmed.contains('\\') {
        let candidate = PathBuf::from(trimmed);
        return is_executable(&candidate).then(|| format_display_path(&candidate));
    }

    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(trimmed);
        if is_executable(&candidate) {
            return Some(format_display_path(&candidate));
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn format_display_path(path: &Path) -> String {
    if let Some(home) = env::var_os("HOME").filter(|value| !value.is_empty()) {
        let home_path = PathBuf::from(home);
        if let Ok(rel) = path.strip_prefix(&home_path) {
            if rel.as_os_str().is_empty() {
                return "~".to_owned();
            }
            return format!("~/{}", rel.display());
        }
    }
    path.display().to_string()
}
