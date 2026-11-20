//! The guest mount plan: a pure description of what the guest may reach. The
//! workspace is mounted read-write at its host path so paths agree with the
//! host; `.agents/` is the one read-only subtree (writable only while a
//! harness-state write grant is active); approved host paths are read-only
//! binds at their host paths. Scratch is guest-local tmpfs. The supervisor
//! turns this plan into SDK mounts and recreates the VM when it changes.

use std::path::{Path, PathBuf};

use crate::project_state::project_agents_directory;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindMount {
    pub host: PathBuf,
    pub guest: PathBuf,
    pub read_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TmpfsMount {
    pub guest: String,
    pub size_mb: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestIdentity {
    pub user: String,
    pub home: String,
    pub uid: u32,
    pub gid: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountPlan {
    pub binds: Vec<BindMount>,
    pub tmpfs: Vec<TmpfsMount>,
    pub identity: GuestIdentity,
}

/// Assemble the plan. `granted_paths` are resolved host paths the gate has
/// approved for reading; `harness_write` is true while a once/session
/// harness-state write grant is active. The guest user matches the host user
/// so `~` and the mounted project path agree; binds are pinned to the host
/// numeric ids because the SDK surfaces unpinned host files as root-owned.
pub fn plan(
    workspace_root: &Path,
    granted_paths: &[PathBuf],
    harness_write: bool,
    memory_mb: u32,
    identity: GuestIdentity,
) -> MountPlan {
    let agents = project_agents_directory(workspace_root);
    let mut binds = vec![
        BindMount {
            host: workspace_root.to_path_buf(),
            guest: workspace_root.to_path_buf(),
            read_only: false,
        },
        BindMount {
            host: agents.clone(),
            guest: agents,
            read_only: !harness_write,
        },
    ];
    for path in granted_paths {
        if path.starts_with(workspace_root) {
            continue;
        }
        binds.push(BindMount {
            host: path.clone(),
            guest: path.clone(),
            read_only: true,
        });
    }
    let tmpfs = vec![TmpfsMount {
        guest: "/tmp".to_owned(),
        size_mb: (memory_mb / 4).clamp(64, 512),
    }];
    MountPlan {
        binds,
        tmpfs,
        identity,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn identity() -> GuestIdentity {
        GuestIdentity {
            user: "dev".to_owned(),
            home: "/home/dev".to_owned(),
            uid: 1000,
            gid: 1000,
        }
    }

    #[test]
    fn the_workspace_is_writable_at_its_host_path_and_agents_is_read_only() {
        let plan = plan(Path::new("/work"), &[], false, 2048, identity());
        assert_eq!(plan.binds[0].host, Path::new("/work"));
        assert_eq!(plan.binds[0].guest, Path::new("/work"));
        assert!(!plan.binds[0].read_only);
        assert_eq!(plan.binds[1].host, Path::new("/work/.agents"));
        assert!(plan.binds[1].read_only);
    }

    #[test]
    fn a_harness_write_grant_makes_agents_writable() {
        let plan = plan(Path::new("/work"), &[], true, 2048, identity());
        assert!(!plan.binds[1].read_only);
    }

    #[test]
    fn granted_outside_paths_are_read_only_and_workspace_paths_are_not_remounted() {
        let granted = [PathBuf::from("/etc/hosts"), PathBuf::from("/work/src")];
        let plan = plan(Path::new("/work"), &granted, false, 2048, identity());
        assert_eq!(plan.binds.len(), 3);
        assert_eq!(plan.binds[2].host, Path::new("/etc/hosts"));
        assert!(plan.binds[2].read_only);
    }

    #[test]
    fn scratch_is_tmpfs_bounded_by_memory_and_the_user_matches_the_host() {
        let mounted = plan(Path::new("/work"), &[], false, 2048, identity());
        assert_eq!(mounted.tmpfs[0].guest, "/tmp");
        assert_eq!(mounted.tmpfs[0].size_mb, 512);
        assert_eq!(mounted.identity.user, "dev");
        assert_eq!(mounted.identity.home, "/home/dev");
        let small = plan(Path::new("/work"), &[], false, 256, identity());
        assert_eq!(small.tmpfs[0].size_mb, 64);
    }
}