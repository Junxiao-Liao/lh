use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{atomic_write::write_atomic, path_normalize::canonicalize_deepest_existing_ancestor};

const APP_DIR: &str = "lh";
const GLOBAL_DIR: &str = "global";
const PROJECTS_DIR: &str = "projects";
const SESSIONS_DIR: &str = "sessions";
const OUTPUT_DIR: &str = "output";
const DEEP_RESEARCH_DIR: &str = "deep_research";
const PASSAGES_DIR: &str = "passages";
const CONFIG_DATABASE: &str = "config.db";
const AUTH_DATABASE: &str = "auth.db";
const WORKSPACE_METADATA_FILE: &str = "workspace.json";
const OFFICIAL_EXTENSIONS_STATE_FILE: &str = "official-extensions.json";
const OFFICIAL_EXTENSIONS_LOCK_FILE: &str = "official-extensions.lock";
const LEGACY_OFFICIAL_SENTINEL: &str = ".official-extensions-seeded";
const LEGACY_OFFICIAL_LOCK: &str = ".official-extensions.lock";
const MAX_SLUG_LEN: usize = 24;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserStateRoots {
    data_dir: PathBuf,
    config_dir: PathBuf,
    cache_dir: PathBuf,
    state_dir: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectStatePaths {
    workspace_key: String,
    root: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct WorkspaceMetadata {
    canonical_root: String,
    created_at_ms: i64,
    last_opened_ms: i64,
}

impl UserStateRoots {
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    pub fn auth_db(&self) -> PathBuf {
        self.data_dir.join(AUTH_DATABASE)
    }

    pub fn global_dir(&self) -> PathBuf {
        self.data_dir.join(GLOBAL_DIR)
    }

    pub fn global_config_db(&self) -> PathBuf {
        self.global_dir().join(CONFIG_DATABASE)
    }

    pub fn global_memory_dir(&self) -> PathBuf {
        self.global_dir().join("memory")
    }

    pub fn global_extensions_dir(&self) -> PathBuf {
        self.global_dir().join("extensions")
    }

    pub fn global_extensions_overrides_dir(&self) -> PathBuf {
        self.global_dir().join("extensions-overrides")
    }

    pub fn global_skills_dir(&self) -> PathBuf {
        self.global_dir().join("skills")
    }

    pub fn global_dynamic_workflows_dir(&self) -> PathBuf {
        self.global_dir().join("dynamic_workflows")
    }

    pub fn global_themes_dir(&self) -> PathBuf {
        self.global_dir().join("themes")
    }

    pub fn official_extensions_state_file(&self) -> PathBuf {
        self.global_dir().join(OFFICIAL_EXTENSIONS_STATE_FILE)
    }

    pub fn official_extensions_lock_file(&self) -> PathBuf {
        self.state_dir.join(OFFICIAL_EXTENSIONS_LOCK_FILE)
    }

    pub fn projects_dir(&self) -> PathBuf {
        self.data_dir.join(PROJECTS_DIR)
    }

    pub fn sandbox_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("sandbox")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.state_dir.join("logs")
    }

    pub fn crash_log(&self) -> PathBuf {
        self.logs_dir().join("crash.log")
    }

    pub fn project(&self, workspace_root: &Path) -> ProjectStatePaths {
        let key = workspace_key(workspace_root);
        let root = self.projects_dir().join(&key);
        ProjectStatePaths {
            workspace_key: key,
            root,
        }
    }

    pub fn protected_directories(&self) -> [PathBuf; 3] {
        [
            canonicalize_deepest_existing_ancestor(&self.data_dir),
            canonicalize_deepest_existing_ancestor(&self.config_dir),
            canonicalize_deepest_existing_ancestor(&self.state_dir),
        ]
    }
}

impl ProjectStatePaths {
    pub fn workspace_key(&self) -> &str {
        &self.workspace_key
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn workspace_metadata_file(&self) -> PathBuf {
        self.root.join(WORKSPACE_METADATA_FILE)
    }

    pub fn config_database(&self) -> PathBuf {
        self.root.join(CONFIG_DATABASE)
    }

    pub fn memory_directory(&self) -> PathBuf {
        self.root.join("memory")
    }

    pub fn extensions_directory(&self) -> PathBuf {
        self.root.join("extensions")
    }

    pub fn extensions_overrides_directory(&self) -> PathBuf {
        self.root.join("extensions-overrides")
    }

    pub fn skills_directory(&self) -> PathBuf {
        self.root.join("skills")
    }

    pub fn dynamic_workflows_directory(&self) -> PathBuf {
        self.root.join("dynamic_workflows")
    }

    pub fn themes_directory(&self) -> PathBuf {
        self.root.join("themes")
    }

    pub fn sessions_directory(&self) -> PathBuf {
        self.root.join(SESSIONS_DIR)
    }

    pub fn session_database(&self, id: &str) -> PathBuf {
        self.sessions_directory().join(format!("{id}.db"))
    }

    pub fn session_directory(&self, id: &str) -> PathBuf {
        self.sessions_directory().join(id)
    }

    pub fn session_output_directory(&self, id: &str) -> PathBuf {
        self.session_directory(id).join(OUTPUT_DIR)
    }

    pub fn session_output_file(&self, id: &str, file_name: &str) -> PathBuf {
        self.session_output_directory(id).join(file_name)
    }

    pub fn session_output_recorded_path(id: &str, file_name: &str) -> String {
        format!("{SESSIONS_DIR}/{id}/{OUTPUT_DIR}/{file_name}")
    }

    pub fn deep_research_directory(&self) -> PathBuf {
        self.root.join(DEEP_RESEARCH_DIR)
    }

    pub fn deep_research_run_database(&self, run_id: &str) -> PathBuf {
        self.deep_research_directory().join(format!("{run_id}.db"))
    }

    pub fn deep_research_run_passages_directory(&self, run_id: &str) -> PathBuf {
        self.deep_research_directory()
            .join(run_id)
            .join(PASSAGES_DIR)
    }

    pub fn deep_research_passage_recorded_path(run_id: &str, passage_id: &str) -> String {
        format!("{DEEP_RESEARCH_DIR}/{run_id}/{PASSAGES_DIR}/{passage_id}.txt")
    }
}

pub fn user_state_roots(home: &Path) -> UserStateRoots {
    resolve_user_state_roots(home, |key| std::env::var_os(key))
}

pub fn current_user_state_roots() -> UserStateRoots {
    let home = resolve_home_from_env(|key| std::env::var_os(key), cfg!(windows));
    resolve_user_state_roots(&home, |key| std::env::var_os(key))
}

pub fn resolve_user_state_roots(
    home: &Path,
    get_var: impl Fn(&str) -> Option<OsString>,
) -> UserStateRoots {
    let data_dir = override_dir(&get_var, "LH_DATA_DIR")
        .unwrap_or_else(|| platform_data_dir(home, &get_var));
    let config_dir = override_dir(&get_var, "LH_CONFIG_DIR")
        .unwrap_or_else(|| platform_config_dir(home, &get_var));
    let cache_dir = override_dir(&get_var, "LH_CACHE_DIR")
        .unwrap_or_else(|| platform_cache_dir(home, &get_var));
    let state_dir = override_dir(&get_var, "LH_STATE_DIR")
        .unwrap_or_else(|| platform_state_dir(home, &get_var));
    UserStateRoots {
        data_dir,
        config_dir,
        cache_dir,
        state_dir,
    }
}

pub fn workspace_key(workspace_root: &Path) -> String {
    let canonical = canonicalize_deepest_existing_ancestor(workspace_root);
    let canonical_text = canonical.to_string_lossy();
    let slug = sanitize_slug(
        canonical
            .file_name()
            .map(|name| name.to_string_lossy())
            .as_deref()
            .unwrap_or(""),
    );
    let mut hasher = Sha256::new();
    hasher.update(canonical_text.as_bytes());
    let digest = hasher.finalize();
    let hash16 = format!(
        "{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7]
    );
    format!("{slug}-{hash16}")
}

pub(crate) fn ensure_project_metadata(project: &ProjectStatePaths, workspace_root: &Path) {
    let path = project.workspace_metadata_file();
    let now = current_epoch_ms();
    let canonical_root = canonicalize_deepest_existing_ancestor(workspace_root)
        .to_string_lossy()
        .into_owned();
    let metadata = match fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<WorkspaceMetadata>(&text).ok())
    {
        Some(mut existing) => {
            existing.canonical_root = canonical_root;
            existing.last_opened_ms = now;
            existing
        }
        None => WorkspaceMetadata {
            canonical_root,
            created_at_ms: now,
            last_opened_ms: now,
        },
    };
    if let Ok(bytes) = serde_json::to_vec_pretty(&metadata) {
        let _ = write_atomic(&path, &bytes);
    }
}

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
        (
            data.join("extensions"),
            roots.global_extensions_dir(),
        ),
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

fn sanitize_slug(raw: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            slug.push(ch);
            last_dash = false;
        } else if ch == '-' || ch.is_whitespace() || ch == '.' {
            if !slug.is_empty() && !last_dash {
                slug.push('-');
                last_dash = true;
            }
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

fn current_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn override_dir(get_var: &impl Fn(&str) -> Option<OsString>, key: &str) -> Option<PathBuf> {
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
fn platform_data_dir(home: &Path, _get_var: &impl Fn(&str) -> Option<OsString>) -> PathBuf {
    home.join("Library")
        .join("Application Support")
        .join(APP_DIR)
}

#[cfg(target_os = "windows")]
fn platform_data_dir(home: &Path, get_var: &impl Fn(&str) -> Option<OsString>) -> PathBuf {
    non_empty(get_var, "LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("AppData").join("Local"))
        .join(APP_DIR)
        .join("data")
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn platform_data_dir(home: &Path, get_var: &impl Fn(&str) -> Option<OsString>) -> PathBuf {
    xdg_dir(get_var, "XDG_DATA_HOME")
        .unwrap_or_else(|| home.join(".local").join("share").join(APP_DIR))
}

#[cfg(target_os = "macos")]
fn platform_config_dir(home: &Path, _get_var: &impl Fn(&str) -> Option<OsString>) -> PathBuf {
    home.join("Library")
        .join("Application Support")
        .join(APP_DIR)
        .join("config")
}

#[cfg(target_os = "windows")]
fn platform_config_dir(home: &Path, get_var: &impl Fn(&str) -> Option<OsString>) -> PathBuf {
    non_empty(get_var, "APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("AppData").join("Roaming"))
        .join(APP_DIR)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn platform_config_dir(home: &Path, get_var: &impl Fn(&str) -> Option<OsString>) -> PathBuf {
    xdg_dir(get_var, "XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config").join(APP_DIR))
}

#[cfg(target_os = "macos")]
fn platform_cache_dir(home: &Path, _get_var: &impl Fn(&str) -> Option<OsString>) -> PathBuf {
    home.join("Library").join("Caches").join(APP_DIR)
}

#[cfg(target_os = "windows")]
fn platform_cache_dir(home: &Path, get_var: &impl Fn(&str) -> Option<OsString>) -> PathBuf {
    non_empty(get_var, "LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("AppData").join("Local"))
        .join(APP_DIR)
        .join("cache")
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn platform_cache_dir(home: &Path, get_var: &impl Fn(&str) -> Option<OsString>) -> PathBuf {
    xdg_dir(get_var, "XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache").join(APP_DIR))
}

#[cfg(target_os = "macos")]
fn platform_state_dir(home: &Path, _get_var: &impl Fn(&str) -> Option<OsString>) -> PathBuf {
    home.join("Library").join("Logs").join(APP_DIR)
}

#[cfg(target_os = "windows")]
fn platform_state_dir(home: &Path, get_var: &impl Fn(&str) -> Option<OsString>) -> PathBuf {
    non_empty(get_var, "LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("AppData").join("Local"))
        .join(APP_DIR)
        .join("state")
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn platform_state_dir(home: &Path, get_var: &impl Fn(&str) -> Option<OsString>) -> PathBuf {
    xdg_dir(get_var, "XDG_STATE_HOME")
        .unwrap_or_else(|| home.join(".local").join("state").join(APP_DIR))
}
