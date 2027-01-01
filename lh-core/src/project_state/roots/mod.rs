mod platform;

use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::project_state::{
    atomic_write::write_atomic, path_normalize::canonicalize_deepest_existing_ancestor,
};

pub(super) use self::platform::relocated_data_dir;
use self::platform::{
    current_epoch_ms, override_dir, platform_cache_dir, platform_config_dir, platform_data_dir,
    platform_state_dir, resolve_home_from_env, sanitize_slug,
};

pub(super) const APP_DIR: &str = "lh";
const GLOBAL_DIR: &str = "global";
const PROJECTS_DIR: &str = "projects";
const SESSIONS_DIR: &str = "sessions";
const OUTPUT_DIR: &str = "output";
const DEEP_RESEARCH_DIR: &str = "deep_research";
const PASSAGES_DIR: &str = "passages";
pub(super) const CONFIG_DATABASE: &str = "config.db";
pub(super) const AUTH_DATABASE: &str = "auth.db";
const WORKSPACE_METADATA_FILE: &str = "workspace.json";
pub(super) const OFFICIAL_EXTENSIONS_STATE_FILE: &str = "official-extensions.json";
pub(super) const OFFICIAL_EXTENSIONS_LOCK_FILE: &str = "official-extensions.lock";
const STATE_UPGRADE_LOCK_FILE: &str = "state-upgrade.lock";
pub(super) const LEGACY_OFFICIAL_SENTINEL: &str = ".official-extensions-seeded";
pub(super) const LEGACY_OFFICIAL_LOCK: &str = ".official-extensions.lock";
pub(super) const MAX_SLUG_LEN: usize = 24;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserStateRoots {
    pub(super) data_dir: PathBuf,
    pub(super) config_dir: PathBuf,
    pub(super) cache_dir: PathBuf,
    pub(super) state_dir: PathBuf,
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
    #[serde(default)]
    last_gc_ms: Option<i64>,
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

    pub(crate) fn state_upgrade_lock_file(&self) -> PathBuf {
        self.state_dir.join(STATE_UPGRADE_LOCK_FILE)
    }

    pub fn projects_dir(&self) -> PathBuf {
        self.data_dir.join(PROJECTS_DIR)
    }

    pub fn sandbox_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("sandbox")
    }

    pub fn mcp_catalog_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("mcp-catalog")
    }

    pub fn staging_dir(&self) -> PathBuf {
        self.cache_dir.join("staging")
    }

    pub fn exports_dir(&self) -> PathBuf {
        self.data_dir.join("exports")
    }

    pub fn host_processes_dir(&self) -> PathBuf {
        self.state_dir.join("host-processes")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.state_dir.join("logs")
    }

    pub fn crash_log(&self) -> PathBuf {
        self.logs_dir().join("crash.log")
    }

    pub fn log_database(&self) -> PathBuf {
        self.logs_dir().join("log.db")
    }

    pub fn project(&self, workspace_root: &Path) -> ProjectStatePaths {
        let key = workspace_key(workspace_root);
        let root = self.projects_dir().join(&key);
        ProjectStatePaths {
            workspace_key: key,
            root,
        }
    }

    pub(super) fn project_directories(&self) -> io::Result<Vec<ProjectStatePaths>> {
        let parent = self.projects_dir();
        match fs::symlink_metadata(&parent) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Ok(Vec::new()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        }
        let mut projects = Vec::new();
        for entry in fs::read_dir(&parent)? {
            let entry = entry?;
            if let Ok(key) = entry.file_name().into_string()
                && is_workspace_key(&key)
                && entry.file_type()?.is_dir()
            {
                projects.push(ProjectStatePaths {
                    workspace_key: key,
                    root: entry.path(),
                });
            }
        }
        Ok(projects)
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

    pub fn saved_memory_directory(&self) -> PathBuf {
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

    pub fn resolve_recorded_path(&self, recorded_path: &str) -> PathBuf {
        self.root.join(recorded_path).components().collect()
    }

    pub fn is_saved_output(&self, path: &Path) -> bool {
        [
            (self.sessions_directory(), OUTPUT_DIR),
            (self.deep_research_directory(), PASSAGES_DIR),
        ]
        .into_iter()
        .any(|(parent, folder)| {
            path.strip_prefix(canonicalize_deepest_existing_ancestor(&parent))
                .is_ok_and(|relative| {
                    let mut parts = relative.components().skip(1);
                    parts.next().is_some_and(|part| part.as_os_str() == folder)
                        && parts.next().is_some()
                })
        })
    }

    pub fn session_output_recorded_path(id: &str, file_name: &str) -> String {
        format!("{SESSIONS_DIR}/{id}/{OUTPUT_DIR}/{file_name}")
    }

    pub fn deep_research_directory(&self) -> PathBuf {
        self.root.join(DEEP_RESEARCH_DIR)
    }
}

pub fn user_state_roots(home: &Path) -> UserStateRoots {
    resolve_user_state_roots(home, |key| std::env::var_os(key))
}

pub(crate) fn current_user_state_roots() -> UserStateRoots {
    let home = resolve_home_from_env(|key| std::env::var_os(key), cfg!(windows));
    resolve_user_state_roots(&home, |key| std::env::var_os(key))
}

pub fn resolve_user_state_roots(
    home: &Path,
    get_var: impl Fn(&str) -> Option<OsString>,
) -> UserStateRoots {
    let data_dir =
        override_dir(&get_var, "LH_DATA_DIR").unwrap_or_else(|| platform_data_dir(home, &get_var));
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
    let hash16: String = digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{slug}-{hash16}")
}

fn is_workspace_key(name: &str) -> bool {
    name.rsplit_once('-').is_some_and(|(slug, hash)| {
        !slug.is_empty()
            && hash.len() == 16
            && hash
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

pub(crate) fn ensure_project_metadata(project: &ProjectStatePaths, workspace_root: &Path) {
    let path = project.workspace_metadata_file();
    let now = current_epoch_ms();
    let canonical_root = canonicalize_deepest_existing_ancestor(workspace_root)
        .to_string_lossy()
        .into_owned();
    let metadata = match read_workspace_metadata(&path) {
        Some(mut existing) => {
            existing.canonical_root = canonical_root;
            existing.last_opened_ms = now;
            existing
        }
        None => WorkspaceMetadata {
            canonical_root,
            created_at_ms: now,
            last_opened_ms: now,
            last_gc_ms: None,
        },
    };
    if let Ok(bytes) = serde_json::to_vec_pretty(&metadata) {
        let _ = write_atomic(&path, &bytes);
    }
}

fn read_workspace_metadata(path: &Path) -> Option<WorkspaceMetadata> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

pub(crate) fn read_last_gc_ms_at(project_root: &Path) -> Option<i64> {
    read_workspace_metadata(&project_root.join(WORKSPACE_METADATA_FILE))?.last_gc_ms
}

pub(crate) fn read_workspace_root_at(project_root: &Path) -> Option<PathBuf> {
    let metadata = read_workspace_metadata(&project_root.join(WORKSPACE_METADATA_FILE))?;
    Some(PathBuf::from(metadata.canonical_root)).filter(|root| root.is_absolute())
}

pub(crate) fn record_last_gc_ms_at(project_root: &Path, now_ms: i64) {
    let path = project_root.join(WORKSPACE_METADATA_FILE);
    let metadata = match read_workspace_metadata(&path) {
        Some(mut existing) => {
            existing.last_gc_ms = Some(now_ms);
            existing
        }
        None => WorkspaceMetadata {
            canonical_root: String::new(),
            created_at_ms: now_ms,
            last_opened_ms: now_ms,
            last_gc_ms: Some(now_ms),
        },
    };
    if let Ok(bytes) = serde_json::to_vec_pretty(&metadata) {
        let _ = write_atomic(&path, &bytes);
    }
}
