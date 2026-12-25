use std::path::{Path, PathBuf};

pub(crate) const LEGACY_AGENTS_DIR: &str = ".agents";

pub(crate) fn legacy_project_root(workspace_root: &Path) -> PathBuf {
    workspace_root.join(LEGACY_AGENTS_DIR)
}

pub(crate) fn legacy_project_config_database(workspace_root: &Path) -> PathBuf {
    legacy_project_root(workspace_root).join("config.db")
}

pub(crate) fn legacy_project_memory_directory(workspace_root: &Path) -> PathBuf {
    legacy_project_root(workspace_root).join("memory")
}

pub(crate) fn legacy_project_extensions_directory(workspace_root: &Path) -> PathBuf {
    legacy_project_root(workspace_root).join("extensions")
}

pub(crate) fn legacy_project_extensions_overrides_directory(workspace_root: &Path) -> PathBuf {
    legacy_project_root(workspace_root).join("extensions-overrides")
}

pub(crate) fn legacy_project_skills_directory(workspace_root: &Path) -> PathBuf {
    legacy_project_root(workspace_root).join("skills")
}

pub(crate) fn legacy_project_dynamic_workflows_directory(workspace_root: &Path) -> PathBuf {
    legacy_project_root(workspace_root).join("dynamic_workflows")
}

pub fn is_read_only_project_path(workspace_root: &Path, path: &Path) -> bool {
    path.starts_with(legacy_project_root(workspace_root))
}

pub fn read_only_project_themes_directory(workspace_root: &Path) -> PathBuf {
    legacy_project_root(workspace_root).join("themes")
}

pub(crate) fn legacy_user_skills_directory(home: &Path) -> PathBuf {
    home.join(LEGACY_AGENTS_DIR).join("skills")
}

pub(crate) fn legacy_deep_research_directories(workspace_root: &Path) -> [PathBuf; 2] {
    ["deep_research", "research"].map(|name| legacy_project_root(workspace_root).join(name))
}

pub(crate) fn legacy_deep_research_prefix() -> String {
    format!("{LEGACY_AGENTS_DIR}/deep_research/")
}

pub(crate) fn legacy_research_prefix() -> String {
    format!("{LEGACY_AGENTS_DIR}/research/")
}

pub(crate) fn legacy_sessions_prefix() -> String {
    format!("{LEGACY_AGENTS_DIR}/sessions/")
}
