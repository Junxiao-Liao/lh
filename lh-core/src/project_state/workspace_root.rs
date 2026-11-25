use std::path::{Path, PathBuf};

use super::path_normalize::canonicalize_clean;
use super::state_error::StateError;
use super::state_tree_plan::ROOT_MARKER;

/// Resolves the workspace root for `start`: the nearest ancestor containing
/// `AGENTS.md`, or `start` itself. `.git` is not consulted, and a marker probe
/// that fails counts as no marker.
///
/// # Errors
///
/// Returns [`StateError::ResolveStart`] when `start` cannot be canonicalized.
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn nearest_ancestor_takes_the_closest_match() {
        let start = Path::new("/work/project/sub/deep");
        let found = nearest_ancestor(start, |directory| directory.ends_with("project"));
        assert_eq!(found, Path::new("/work/project"));
    }

    #[test]
    fn nearest_ancestor_falls_back_to_start() {
        let start = Path::new("/work/project");
        let found = nearest_ancestor(start, |_| false);
        assert_eq!(found, start);
    }
}
