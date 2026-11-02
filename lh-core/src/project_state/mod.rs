//! Workspace root resolution and the additive `.agents/` state tree.

mod state_error;
mod state_tree_creation;
mod state_tree_plan;
mod strings;
mod workspace_root;

pub use state_error::StateError;
pub use workspace_root::resolve_workspace_root;

use std::path::{Path, PathBuf};

/// Creates the state tree under `workspace_root` and returns its `.agents/`
/// directory. Existing files and directories are never rewritten.
pub fn ensure_state_tree(workspace_root: &Path) -> Result<PathBuf, StateError> {
    let plan = state_tree_plan::StatePlan::for_root(workspace_root);
    state_tree_creation::create(&plan)?;
    Ok(plan.agents)
}
