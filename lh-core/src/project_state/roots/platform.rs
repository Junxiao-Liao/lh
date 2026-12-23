use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use super::{
    APP_DIR, AUTH_DATABASE, CONFIG_DATABASE, LEGACY_OFFICIAL_LOCK, LEGACY_OFFICIAL_SENTINEL,
    MAX_SLUG_LEN, UserStateRoots,
};

pub(crate) fn migrate_legacy_root_if_needed(roots: &UserStateRoots, home: &Path) {
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        let legacy = home.join(".local").join("share").join(APP_DIR);
        if legacy != roots.data_dir
            && !roots.data_dir.exists()
            && (legacy.join(AUTH_DATABASE).is_file() || legacy.join(CONFIG_DATABASE).is_file())
            && let Some(parent) = roots.data_dir.parent()
            && fs::create_dir_all(parent).is_ok()
        {
            let _ = fs::rename(&legacy, &roots.data_dir);
        }
    }
    migrate_legacy_global_layout(roots);
}

pub(crate) fn migrate_legacy_global_layout(roots: &UserStateRoots) {
    let data = roots.data_dir();
    let global = roots.global_dir();
    let move_pairs = [
        (data.join(CONFIG_DATABASE), global.join(CONFIG_DATABASE)),
        (data.join("extensions"), roots.global_extensions_dir()),
        (
            data.join("extensions-overrides"),
            roots.global_extensions_overrides_dir(),
        ),
        (data.join("skills"), roots.global_skills_dir()),
        (
            data.join("dynamic_workflows"),
            roots.global_dynamic_workflows_dir(),
        ),
        (data.join("themes"), roots.global_themes_dir()),
        (
            data.join(LEGACY_OFFICIAL_SENTINEL),
            roots.official_extensions_state_file(),
        ),
    ];
    let has_legacy = move_pairs
        .iter()
        .any(|(from, to)| from.exists() && !to.exists())
        || (data.join("cache").join("sandbox").is_dir() && !roots.sandbox_cache_dir().exists())
        || (data.join("logs").is_dir() && !roots.logs_dir().exists())
        || (data.join(LEGACY_OFFICIAL_LOCK).exists()
            && !roots.official_extensions_lock_file().exists());
    if !has_legacy {
        return;
    }
    let _ = fs::create_dir_all(&global);
    for (from, to) in move_pairs {
        if from.exists() && !to.exists() {
            if let Some(parent) = to.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if from.file_name().and_then(|name| name.to_str()) == Some(CONFIG_DATABASE) {
                for suffix in ["", "-wal", "-shm"] {
                    let mut source_name = from.as_os_str().to_os_string();
                    source_name.push(suffix);
                    let mut dest_name = to.as_os_str().to_os_string();
                    dest_name.push(suffix);
                    let source_path = Path::new(&source_name);
                    if source_path.exists() {
                        let _ = fs::rename(source_path, Path::new(&dest_name));
                    }
                }
            } else {
                let _ = fs::rename(&from, &to);
            }
        }
    }
    let legacy_sandbox = data.join("cache").join("sandbox");
    let target_sandbox = roots.sandbox_cache_dir();
    if legacy_sandbox.is_dir() && !target_sandbox.exists() {
        if let Some(parent) = target_sandbox.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::rename(&legacy_sandbox, &target_sandbox);
    }
    let legacy_logs = data.join("logs");
    let target_logs = roots.logs_dir();
    if legacy_logs.is_dir() && !target_logs.exists() {
        if let Some(parent) = target_logs.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::rename(&legacy_logs, &target_logs);
    }
    let legacy_lock = data.join(LEGACY_OFFICIAL_LOCK);
    let target_lock = roots.official_extensions_lock_file();
    if legacy_lock.exists() && !target_lock.exists() {
        if let Some(parent) = target_lock.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::rename(&legacy_lock, &target_lock);
    }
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

pub(crate) fn resolve_home_from_env(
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
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("AppData").join("Local"))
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
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("AppData").join("Roaming"))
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
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("AppData").join("Local"))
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
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("AppData").join("Local"))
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
