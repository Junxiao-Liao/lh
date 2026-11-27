use std::path::{Path, PathBuf};

use super::path_normalize::canonicalize_clean;
use super::state_error::StateError;
use super::state_tree_plan::ROOT_MARKER;

pub fn resolve_workspace_root(start: &Path) -> Result<PathBuf, StateError> {
    let canonical = canonicalize_clean(start).map_err(|source| StateError::ResolveStart {
        path: start.to_path_buf(),
        source,
    })?;
    let root = nearest_ancestor(&canonical, |directory| {
        directory.join(ROOT_MARKER).is_file()
    });
    Ok(root.to_path_buf())
}

fn nearest_ancestor(start: &Path, contains: impl Fn(&Path) -> bool) -> &Path {
    start
        .ancestors()
        .find(|directory| contains(directory))
        .unwrap_or(start)
}
