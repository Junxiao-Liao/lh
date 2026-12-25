mod atomic_write;
pub(crate) mod legacy_read_only;
mod path_normalize;
mod roots;
mod staging;
mod state_error;
mod state_paths;
mod strings;
mod user_paths;
mod workspace_root;

pub use atomic_write::write_atomic;
pub use legacy_read_only::read_only_project_themes_directory;
pub(crate) use legacy_read_only::{
    copy_directory_if_empty, copy_file_if_missing, legacy_deep_research_prefix,
    legacy_project_config_database, legacy_project_dynamic_workflows_directory,
    legacy_project_extensions_directory, legacy_project_extensions_overrides_directory,
    legacy_project_memory_directory, legacy_project_skills_directory, legacy_research_prefix,
    legacy_sessions_prefix,
};
pub(crate) use path_normalize::{
    canonicalize_clean, canonicalize_deepest_existing_ancestor, normalize_lexically,
    strip_windows_verbatim_prefix,
};
pub use roots::{
    ProjectStatePaths, UserStateRoots, current_user_state_roots, resolve_user_state_roots,
    user_state_roots, workspace_key,
};
pub(crate) use roots::{
    ensure_project_metadata, migrate_legacy_root_if_needed, read_last_gc_ms_at,
    record_last_gc_ms_at, resolve_home_from_env,
};
pub(crate) use staging::stale_staging_bytes;
pub use staging::{StagingDirectory, move_dir_or_copy, move_file_or_copy, sweep_stale_staging};
pub use state_error::StateError;
pub(crate) use state_paths::{
    deep_research_directory, deep_research_passage_recorded_path, deep_research_run_database,
    deep_research_run_passages_directory, project_config_database,
    project_dynamic_workflows_directory, project_extensions_overrides_directory,
    project_memory_directory, project_skills_directory,
};
pub use state_paths::{
    project_extensions_directory, project_state_directory, project_themes_directory,
    session_directory, session_output_directory, session_output_file, session_output_recorded_path,
    sessions_directory,
};
pub(crate) use user_paths::{
    global_dynamic_workflows_directory, user_agents_skills_directory, user_auth_database,
    user_config_database, user_extensions_overrides_directory, user_skills_directory,
};
pub use user_paths::{
    global_themes_directory, sandbox_cache_directory, user_crash_log_path, user_data_directory,
    user_exports_directory, user_extensions_directory, user_staging_directory,
};
pub use workspace_root::resolve_workspace_root;

use std::fs;
use std::path::{Path, PathBuf};

pub fn migrate_user_state_if_needed(home: &Path) {
    let roots = user_state_roots(home);
    migrate_legacy_root_if_needed(&roots, home);
}

pub fn ensure_state_tree(workspace_root: &Path) -> Result<PathBuf, StateError> {
    require_directory(workspace_root)?;
    let home = resolve_home_from_env(|key| std::env::var_os(key), cfg!(windows));
    let roots = user_state_roots(&home);
    migrate_legacy_root_if_needed(&roots, &home);
    let project = roots.project(workspace_root);
    ensure_directory(project.root())?;
    ensure_project_metadata(&project, workspace_root);
    let _ = copy_file_if_missing(
        &legacy_project_config_database(workspace_root),
        &project.config_database(),
    );
    let _ = copy_directory_if_empty(
        &legacy_project_memory_directory(workspace_root),
        &project.memory_directory(),
    );
    Ok(project.root().to_path_buf())
}

fn require_directory(path: &Path) -> Result<(), StateError> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => Err(StateError::NotADirectory {
            path: path.to_path_buf(),
        }),
        Err(source) => Err(StateError::InspectPath {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn ensure_directory(path: &Path) -> Result<(), StateError> {
    match fs::create_dir_all(path) {
        Ok(()) => Ok(()),
        Err(_) if path.is_file() => Err(StateError::NotADirectory {
            path: path.to_path_buf(),
        }),
        Err(source) => Err(StateError::CreateDirectory {
            path: path.to_path_buf(),
            source,
        }),
    }
}
