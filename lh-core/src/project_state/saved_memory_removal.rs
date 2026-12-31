use std::{fs, io, path::Path};

use super::{
    roots::{ProjectStatePaths, UserStateRoots},
    state_error::StateError,
    upgrade_lock::with_upgrade_lock,
};

pub(super) fn delete_saved_memory(roots: &UserStateRoots) -> Vec<StateError> {
    let projects = match roots.project_directories() {
        Ok(projects) => projects,
        Err(source) => {
            return vec![StateError::InspectPath {
                path: roots.projects_dir(),
                source,
            }];
        }
    };
    if !projects.iter().any(has_saved_memory) {
        return Vec::new();
    }
    with_upgrade_lock(roots, || {
        Ok(projects
            .iter()
            .filter(|project| has_saved_memory(project))
            .filter_map(|project| delete_folder(&project.saved_memory_directory()).err())
            .collect())
    })
    .unwrap_or_else(|error| vec![error])
}

fn has_saved_memory(project: &ProjectStatePaths) -> bool {
    fs::symlink_metadata(project.saved_memory_directory()).is_ok_and(|metadata| metadata.is_dir())
}

fn delete_folder(path: &Path) -> Result<(), StateError> {
    match fs::remove_dir_all(path) {
        Err(source) if source.kind() != io::ErrorKind::NotFound => {
            Err(StateError::DeleteSavedMemory {
                path: path.to_path_buf(),
                source,
            })
        }
        _ => Ok(()),
    }
}
