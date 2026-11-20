use std::path::{Path, PathBuf};

use super::state_tree_plan::{AGENTS_DIR, SESSIONS_DIR};

pub fn sessions_directory(workspace_root: &Path) -> PathBuf {
    workspace_root.join(AGENTS_DIR).join(SESSIONS_DIR)
}

pub fn project_agents_directory(workspace_root: &Path) -> PathBuf {
    workspace_root.join(AGENTS_DIR)
}

pub fn project_config_database(workspace_root: &Path) -> PathBuf {
    workspace_root.join(AGENTS_DIR).join("config.db")
}

pub fn session_output_directory(workspace_root: &Path, id: &str) -> PathBuf {
    sessions_directory(workspace_root).join(id)
}

pub fn session_output_recorded_path(id: &str, file_name: &str) -> String {
    format!("{AGENTS_DIR}/{SESSIONS_DIR}/{id}/{file_name}")
}

pub fn project_memory_directory(workspace_root: &Path) -> PathBuf {
    workspace_root.join(AGENTS_DIR).join("memory")
}

pub fn project_extensions_directory(workspace_root: &Path) -> PathBuf {
    workspace_root.join(AGENTS_DIR).join("extensions")
}

pub fn extension_cache_directory(workspace_root: &Path, name: &str) -> PathBuf {
    workspace_root
        .join(AGENTS_DIR)
        .join("cache")
        .join("extensions")
        .join(name)
}
