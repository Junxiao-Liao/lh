use std::path::{Path, PathBuf};

use crate::project_state::{canonicalize_deepest_existing_ancestor, current_user_state_roots};

use super::mount_plan::{BindMount, DirectoryMask};

pub(super) fn lh_directories() -> Vec<PathBuf> {
    let roots = current_user_state_roots();
    roots
        .protected_directories()
        .into_iter()
        .chain([canonicalize_deepest_existing_ancestor(roots.cache_dir())])
        .collect()
}

pub(super) fn is_private(path: &Path, private_directories: &[PathBuf]) -> bool {
    let canonical = canonicalize_deepest_existing_ancestor(path);
    private_directories
        .iter()
        .any(|private| canonical.starts_with(private))
}

pub(super) fn masks_for(
    binds: &[BindMount],
    private_directories: &[PathBuf],
) -> Vec<DirectoryMask> {
    let mut masks: Vec<DirectoryMask> = binds
        .iter()
        .flat_map(|bind| {
            let host = canonicalize_deepest_existing_ancestor(&bind.host);
            private_directories.iter().filter_map(move |private| {
                Some(DirectoryMask {
                    host: private.clone(),
                    guest: bind.guest.join(private.strip_prefix(&host).ok()?),
                })
            })
        })
        .collect();
    masks.sort_by(|left, right| left.guest.cmp(&right.guest));
    masks.dedup_by(|later, earlier| later.guest.starts_with(&earlier.guest));
    masks
}
