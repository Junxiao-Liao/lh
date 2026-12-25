use std::path::{Path, PathBuf};

use super::private_directories::{is_private, masks_for};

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
pub struct DirectoryMask {
    pub host: PathBuf,
    pub guest: PathBuf,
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
    pub masks: Vec<DirectoryMask>,
    pub identity: GuestIdentity,
}

pub(super) fn plan(
    workspace_root: &Path,
    granted_paths: &[PathBuf],
    private_directories: &[PathBuf],
    memory_mb: u32,
    identity: GuestIdentity,
) -> MountPlan {
    let mut binds = vec![BindMount {
        host: workspace_root.to_path_buf(),
        guest: workspace_root.to_path_buf(),
        read_only: false,
    }];
    let tmpfs = vec![
        TmpfsMount {
            guest: "/tmp".to_owned(),
            size_mb: (memory_mb / 4).clamp(64, 512),
        },
        TmpfsMount {
            guest: "/var/tmp".to_owned(),
            size_mb: (memory_mb / 8).clamp(32, 256),
        },
    ];
    for path in granted_paths {
        if path.starts_with(workspace_root)
            || guest_private_path(path, &tmpfs)
            || is_private(path, private_directories)
        {
            continue;
        }
        binds.push(BindMount {
            host: path.clone(),
            guest: path.clone(),
            read_only: true,
        });
    }
    let masks = masks_for(&binds, private_directories);
    MountPlan {
        binds,
        tmpfs,
        masks,
        identity,
    }
}

fn guest_private_path(path: &Path, tmpfs: &[TmpfsMount]) -> bool {
    tmpfs.iter().any(|mount| {
        let root = Path::new(&mount.guest);
        path == root || path.starts_with(root)
    })
}
