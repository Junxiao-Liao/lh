use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use super::{APP_DIR, MAX_SLUG_LEN, UserStateRoots};

pub(crate) fn relocated_data_dir(roots: &UserStateRoots, home: &Path) -> Option<PathBuf> {
    let old = home.join(".local").join("share").join(APP_DIR);
    let is_default = roots.data_dir == platform_data_dir(home, &|key| std::env::var_os(key));
    (cfg!(any(target_os = "macos", target_os = "windows")) && is_default && old != roots.data_dir)
        .then_some(old)
}

pub(super) fn sanitize_slug(raw: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            slug.push(ch);
            last_dash = false;
        } else if (ch == '-' || ch.is_whitespace() || ch == '.') && !slug.is_empty() && !last_dash {
            slug.push('-');
            last_dash = true;
        }
        if slug.len() >= MAX_SLUG_LEN {
            break;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "workspace".to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub(super) fn current_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as i64)
}

pub(super) fn override_dir(
    get_var: &impl Fn(&str) -> Option<OsString>,
    key: &str,
) -> Option<PathBuf> {
    non_empty(get_var, key).map(PathBuf::from)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn xdg_dir(get_var: &impl Fn(&str) -> Option<OsString>, key: &str) -> Option<PathBuf> {
    let value = non_empty(get_var, key)?;
    let path = PathBuf::from(value);
    if path.is_absolute() {
        Some(path.join(APP_DIR))
    } else {
        None
    }
}

fn non_empty(get_var: &impl Fn(&str) -> Option<OsString>, key: &str) -> Option<OsString> {
    get_var(key).filter(|value| !value.is_empty())
}

pub(super) fn resolve_home_from_env(
    get_var: impl Fn(&str) -> Option<OsString>,
    is_windows: bool,
) -> PathBuf {
    if let Some(home) = non_empty(&get_var, "HOME") {
        return PathBuf::from(home);
    }
    if is_windows {
        if let Some(profile) = non_empty(&get_var, "USERPROFILE") {
            return PathBuf::from(profile);
        }
        if let (Some(drive), Some(path)) = (
            non_empty(&get_var, "HOMEDRIVE"),
            non_empty(&get_var, "HOMEPATH"),
        ) {
            let mut combined = PathBuf::from(drive);
            combined.push(path);
            return combined;
        }
    }
    PathBuf::from(".")
}

#[cfg(target_os = "macos")]
pub(super) fn platform_data_dir(
    home: &Path,
    _get_var: &impl Fn(&str) -> Option<OsString>,
) -> PathBuf {
    home.join("Library")
        .join("Application Support")
        .join(APP_DIR)
}

#[cfg(target_os = "windows")]
pub(super) fn platform_data_dir(
    home: &Path,
    get_var: &impl Fn(&str) -> Option<OsString>,
) -> PathBuf {
    non_empty(get_var, "LOCALAPPDATA")
        .map_or_else(|| home.join("AppData").join("Local"), PathBuf::from)
        .join(APP_DIR)
        .join("data")
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(super) fn platform_data_dir(
    home: &Path,
    get_var: &impl Fn(&str) -> Option<OsString>,
) -> PathBuf {
    xdg_dir(get_var, "XDG_DATA_HOME")
        .unwrap_or_else(|| home.join(".local").join("share").join(APP_DIR))
}

#[cfg(target_os = "macos")]
pub(super) fn platform_config_dir(
    home: &Path,
    _get_var: &impl Fn(&str) -> Option<OsString>,
) -> PathBuf {
    home.join("Library")
        .join("Application Support")
        .join(APP_DIR)
        .join("config")
}

#[cfg(target_os = "windows")]
pub(super) fn platform_config_dir(
    home: &Path,
    get_var: &impl Fn(&str) -> Option<OsString>,
) -> PathBuf {
    non_empty(get_var, "APPDATA")
        .map_or_else(|| home.join("AppData").join("Roaming"), PathBuf::from)
        .join(APP_DIR)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(super) fn platform_config_dir(
    home: &Path,
    get_var: &impl Fn(&str) -> Option<OsString>,
) -> PathBuf {
    xdg_dir(get_var, "XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config").join(APP_DIR))
}

#[cfg(target_os = "macos")]
pub(super) fn platform_cache_dir(
    home: &Path,
    _get_var: &impl Fn(&str) -> Option<OsString>,
) -> PathBuf {
    home.join("Library").join("Caches").join(APP_DIR)
}

#[cfg(target_os = "windows")]
pub(super) fn platform_cache_dir(
    home: &Path,
    get_var: &impl Fn(&str) -> Option<OsString>,
) -> PathBuf {
    non_empty(get_var, "LOCALAPPDATA")
        .map_or_else(|| home.join("AppData").join("Local"), PathBuf::from)
        .join(APP_DIR)
        .join("cache")
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(super) fn platform_cache_dir(
    home: &Path,
    get_var: &impl Fn(&str) -> Option<OsString>,
) -> PathBuf {
    xdg_dir(get_var, "XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache").join(APP_DIR))
}

#[cfg(target_os = "macos")]
pub(super) fn platform_state_dir(
    home: &Path,
    _get_var: &impl Fn(&str) -> Option<OsString>,
) -> PathBuf {
    home.join("Library").join("Logs").join(APP_DIR)
}

#[cfg(target_os = "windows")]
pub(super) fn platform_state_dir(
    home: &Path,
    get_var: &impl Fn(&str) -> Option<OsString>,
) -> PathBuf {
    non_empty(get_var, "LOCALAPPDATA")
        .map_or_else(|| home.join("AppData").join("Local"), PathBuf::from)
        .join(APP_DIR)
        .join("state")
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(super) fn platform_state_dir(
    home: &Path,
    get_var: &impl Fn(&str) -> Option<OsString>,
) -> PathBuf {
    xdg_dir(get_var, "XDG_STATE_HOME")
        .unwrap_or_else(|| home.join(".local").join("state").join(APP_DIR))
}
