mod atomic_write;
mod database_copy;
mod database_files;
pub(crate) mod legacy_read_only;
mod path_normalize;
mod project_import;
mod roots;
mod saved_memory_removal;
mod staging;
mod state_error;
mod state_paths;
mod strings;
mod upgrade_lock;
mod user_paths;
mod user_state_upgrade;
mod workspace_root;

pub use atomic_write::write_atomic;
pub(crate) use atomic_write::write_new_file;
pub(crate) use database_copy::copy_database;
pub(crate) use database_files::{
    database_opening_lock, database_sidecars, database_use_lock, database_write_ahead_log,
    older_database_coordination, older_database_opening_lock,
};
pub use legacy_read_only::{is_read_only_project_path, read_only_project_themes_directory};
pub(crate) use legacy_read_only::{
    legacy_deep_research_directories, legacy_project_dynamic_workflows_directory,
    legacy_project_extensions_directory, legacy_project_extensions_overrides_directory,
    legacy_project_skills_directory, legacy_sessions_prefix,
};
pub(crate) use path_normalize::{
    canonicalize_clean, canonicalize_deepest_existing_ancestor, normalize_lexically,
    strip_windows_verbatim_prefix,
};
pub use roots::{
    ProjectStatePaths, UserStateRoots, resolve_user_state_roots, user_state_roots, workspace_key,
};
pub(crate) use roots::{
    current_user_state_roots, ensure_project_metadata, read_last_gc_ms_at, read_workspace_root_at,
    record_last_gc_ms_at,
};
pub use staging::{StagingDirectory, move_file_or_copy};
pub(crate) use staging::{move_dir_or_copy, stale_staging_bytes, sweep_stale_staging};
pub use state_error::StateError;
pub(crate) use state_paths::{
    project_config_database, project_dynamic_workflows_directory,
    project_extensions_overrides_directory, project_skills_directory, session_output_file,
    session_output_recorded_path,
};
pub use state_paths::{
    project_extensions_directory, project_state_paths, project_themes_directory, session_directory,
    session_output_directory, sessions_directory,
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

pub fn migrate_user_state_if_needed(home: &Path) -> Result<(), StateError> {
    user_state_upgrade::move_old_user_state(&user_state_roots(home), home)
}

pub fn delete_saved_project_memory(home: &Path) -> Vec<StateError> {
    saved_memory_removal::delete_saved_memory(&user_state_roots(home))
}

pub fn ensure_state_tree(workspace_root: &Path) -> Result<PathBuf, StateError> {
    require_directory(workspace_root)?;
    let roots = current_user_state_roots();
    let project = roots.project(workspace_root);
    ensure_directory(project.root())?;
    ensure_project_metadata(&project, workspace_root);
    project_import::import_old_project_settings(workspace_root, &project, &roots)?;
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
