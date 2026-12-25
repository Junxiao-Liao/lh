use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::project_state::user_state_roots;

use super::keys::StoragePolicy;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredProject {
    pub workspace_key: String,
    pub directory: PathBuf,
    pub config_database: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectLimits {
    pub project: StoredProject,
    pub policy: StoragePolicy,
}

pub fn stored_projects(home: &Path, workspace_root: Option<&Path>) -> Vec<StoredProject> {
    let roots = user_state_roots(home);
    let directories = match workspace_root {
        Some(workspace) => vec![roots.project(workspace).root().to_path_buf()],
        None => fs::read_dir(roots.projects_dir())
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .collect(),
    };
    let mut projects: Vec<StoredProject> = directories
        .into_iter()
        .filter(|directory| directory.is_dir())
        .filter_map(stored_project)
        .collect();
    projects.sort_by(|left, right| left.workspace_key.cmp(&right.workspace_key));
    projects
}

fn stored_project(directory: PathBuf) -> Option<StoredProject> {
    Some(StoredProject {
        workspace_key: directory.file_name()?.to_string_lossy().into_owned(),
        config_database: directory.join("config.db"),
        directory,
    })
}
