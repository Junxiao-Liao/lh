//! Workspace root resolution, the additive `.agents/` state tree and the user
//! data paths.

mod atomic_write;
mod path_normalize;
mod state_error;
mod state_paths;
mod state_tree_creation;
mod state_tree_plan;
mod strings;
mod user_paths;
mod workspace_root;

pub use atomic_write::write_atomic;
pub(crate) use path_normalize::{canonicalize_clean, strip_windows_verbatim_prefix};
pub use state_error::StateError;
pub use state_paths::{
    project_agents_directory, project_config_database,
    project_extensions_directory, project_extensions_overrides_directory, project_memory_directory,
    project_skills_directory, research_directory, research_passage_recorded_path,
    research_run_database, research_run_passages_directory, session_output_directory,
    session_output_recorded_path, sessions_directory,
};
pub use user_paths::{
    sandbox_cache_directory, user_auth_database, user_config_database, user_data_directory,
    user_extensions_directory, user_extensions_overrides_directory, user_skills_directory,
};
pub use workspace_root::resolve_workspace_root;

use std::path::{Path, PathBuf};

/// Creates the state tree under `workspace_root` and returns its `.agents/`
/// directory. Existing files and directories are never rewritten.
pub fn ensure_state_tree(workspace_root: &Path) -> Result<PathBuf, StateError> {
    let plan = state_tree_plan::StatePlan::for_root(workspace_root);
    state_tree_creation::create(&plan)?;
    Ok(plan.agents)
}
