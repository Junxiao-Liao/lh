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

pub fn project_extensions_overrides_directory(workspace_root: &Path) -> PathBuf {
    workspace_root.join(AGENTS_DIR).join("extensions-overrides")
}

pub fn project_skills_directory(workspace_root: &Path) -> PathBuf {
    workspace_root.join(AGENTS_DIR).join("skills")
}

pub fn deep_research_directory(workspace_root: &Path) -> PathBuf {
    workspace_root.join(AGENTS_DIR).join("deep_research")
}

pub fn deep_research_run_database(workspace_root: &Path, run_id: &str) -> PathBuf {
    deep_research_directory(workspace_root).join(format!("{run_id}.db"))
}

pub fn deep_research_run_passages_directory(workspace_root: &Path, run_id: &str) -> PathBuf {
    deep_research_directory(workspace_root)
        .join(run_id)
        .join("passages")
}

pub fn deep_research_passage_recorded_path(run_id: &str, passage_id: &str) -> String {
    format!("{AGENTS_DIR}/deep_research/{run_id}/passages/{passage_id}.txt")
}

pub(crate) fn legacy_deep_research_directory(workspace_root: &Path) -> PathBuf {
    workspace_root.join(AGENTS_DIR).join("research")
}

pub(crate) fn legacy_deep_research_run_database(workspace_root: &Path, run_id: &str) -> PathBuf {
    legacy_deep_research_directory(workspace_root).join(format!("{run_id}.db"))
}
