use std::{
    fs, io,
    path::{Path, PathBuf},
};

use super::{
    database_copy::copy_database,
    legacy_read_only::{legacy_project_config_database, legacy_project_memory_directory},
    roots::{ProjectStatePaths, UserStateRoots},
    staging::temp_sibling,
    state_error::{StateError, path_exists},
    upgrade_lock::with_upgrade_lock,
};

struct Import {
    copy: fn(&Path, &Path) -> io::Result<()>,
    source: PathBuf,
    destination: PathBuf,
}

pub(super) fn import_old_project_state(
    workspace_root: &Path,
    project: &ProjectStatePaths,
    roots: &UserStateRoots,
) -> Result<(), StateError> {
    let imports = [
        Import {
            copy: copy_database,
            source: legacy_project_config_database(workspace_root),
            destination: project.config_database(),
        },
        Import {
            copy: copy_directory,
            source: legacy_project_memory_directory(workspace_root),
            destination: project.memory_directory(),
        },
    ];
    let pending = imports
        .iter()
        .map(is_pending)
        .collect::<Result<Vec<_>, _>>()?;
    if !pending.contains(&true) {
        return Ok(());
    }
    with_upgrade_lock(roots, || imports.iter().try_for_each(run_import))
}

fn is_pending(import: &Import) -> Result<bool, StateError> {
    Ok(import.source.exists() && !path_exists(&import.destination)?)
}

fn run_import(import: &Import) -> Result<(), StateError> {
    if !is_pending(import)? {
        return Ok(());
    }
    (import.copy)(&import.source, &import.destination).map_err(|source| {
        StateError::ImportProjectState {
            from: import.source.clone(),
            to: import.destination.clone(),
            source,
        }
    })
}

fn copy_directory(source: &Path, destination: &Path) -> io::Result<()> {
    let partial = temp_sibling(destination);
    let copied =
        copy_directory_entries(source, &partial).and_then(|()| fs::rename(&partial, destination));
    if copied.is_err() {
        let _ = fs::remove_dir_all(&partial);
    }
    copied
}

fn copy_directory_entries(source: &Path, destination: &Path) -> io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = destination.join(entry.file_name());
        if kind.is_dir() {
            copy_directory_entries(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}
