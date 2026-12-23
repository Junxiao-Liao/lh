use std::path::{Path, PathBuf};

use super::roots::{ProjectStatePaths, current_user_state_roots};

pub fn project_state_directory(workspace_root: &Path) -> PathBuf {
    current_user_state_roots()
        .project(workspace_root)
        .root()
        .to_path_buf()
}

pub fn sessions_directory(workspace_root: &Path) -> PathBuf {
    current_user_state_roots()
        .project(workspace_root)
        .sessions_directory()
}

pub(crate) fn project_config_database(workspace_root: &Path) -> PathBuf {
    current_user_state_roots()
        .project(workspace_root)
        .config_database()
}

pub fn session_directory(workspace_root: &Path, id: &str) -> PathBuf {
    current_user_state_roots()
        .project(workspace_root)
        .session_directory(id)
}

pub fn session_output_directory(workspace_root: &Path, id: &str) -> PathBuf {
    current_user_state_roots()
        .project(workspace_root)
        .session_output_directory(id)
}

pub fn session_output_file(workspace_root: &Path, id: &str, file_name: &str) -> PathBuf {
    current_user_state_roots()
        .project(workspace_root)
        .session_output_file(id, file_name)
}

pub fn session_output_recorded_path(id: &str, file_name: &str) -> String {
    ProjectStatePaths::session_output_recorded_path(id, file_name)
}

pub(crate) fn project_memory_directory(workspace_root: &Path) -> PathBuf {
    current_user_state_roots()
        .project(workspace_root)
        .memory_directory()
}

pub fn project_extensions_directory(workspace_root: &Path) -> PathBuf {
    current_user_state_roots()
        .project(workspace_root)
        .extensions_directory()
}

pub(crate) fn project_extensions_overrides_directory(workspace_root: &Path) -> PathBuf {
    current_user_state_roots()
        .project(workspace_root)
        .extensions_overrides_directory()
}

pub(crate) fn project_skills_directory(workspace_root: &Path) -> PathBuf {
    current_user_state_roots()
        .project(workspace_root)
        .skills_directory()
}

pub(crate) fn project_dynamic_workflows_directory(workspace_root: &Path) -> PathBuf {
    current_user_state_roots()
        .project(workspace_root)
        .dynamic_workflows_directory()
}

pub fn project_themes_directory(workspace_root: &Path) -> PathBuf {
    current_user_state_roots()
        .project(workspace_root)
        .themes_directory()
}

pub(crate) fn deep_research_directory(workspace_root: &Path) -> PathBuf {
    current_user_state_roots()
        .project(workspace_root)
        .deep_research_directory()
}

pub(crate) fn deep_research_run_database(workspace_root: &Path, run_id: &str) -> PathBuf {
    current_user_state_roots()
        .project(workspace_root)
        .deep_research_run_database(run_id)
}

pub(crate) fn deep_research_run_passages_directory(workspace_root: &Path, run_id: &str) -> PathBuf {
    current_user_state_roots()
        .project(workspace_root)
        .deep_research_run_passages_directory(run_id)
}

pub(crate) fn deep_research_passage_recorded_path(run_id: &str, passage_id: &str) -> String {
    ProjectStatePaths::deep_research_passage_recorded_path(run_id, passage_id)
}
