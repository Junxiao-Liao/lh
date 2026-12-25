use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use super::{
    atomic_write::write_atomic,
    database_files::{database_sidecars, database_write_ahead_log},
    legacy_read_only::{legacy_project_config_database, legacy_project_memory_directory},
    roots::{ProjectStatePaths, UserStateRoots},
    staging::temp_sibling,
    state_error::{StateError, path_exists},
    upgrade_lock::with_upgrade_lock,
};

const SNAPSHOT_ATTEMPTS: usize = 5;

struct Import {
    copy: fn(&Path, &Path) -> io::Result<()>,
    source: PathBuf,
    destination: PathBuf,
}

struct DatabaseSnapshot {
    database: Vec<u8>,
    write_ahead_log: Option<Vec<u8>>,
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
    Ok(path_exists(&import.source)? && !path_exists(&import.destination)?)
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

fn copy_database(source: &Path, destination: &Path) -> io::Result<()> {
    let snapshot = read_database_snapshot(source)?;
    let written = write_database_snapshot(&snapshot, destination);
    if written.is_err() {
        remove_sidecars(destination);
    }
    written
}

fn read_database_snapshot(database: &Path) -> io::Result<DatabaseSnapshot> {
    (0..SNAPSHOT_ATTEMPTS)
        .find_map(|_| read_unchanged_database(database).transpose())
        .unwrap_or_else(|| Err(io::ErrorKind::ResourceBusy.into()))
}

fn read_unchanged_database(database: &Path) -> io::Result<Option<DatabaseSnapshot>> {
    let log = database_write_ahead_log(database);
    let versions = || Ok::<_, io::Error>((file_version(database)?, file_version(&log)?));
    let before = versions()?;
    let snapshot = DatabaseSnapshot {
        database: fs::read(database)?,
        write_ahead_log: before.1.map(|_| fs::read(&log)).transpose()?,
    };
    Ok((versions()? == before).then_some(snapshot))
}

fn file_version(path: &Path) -> io::Result<Option<(u64, SystemTime)>> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(Some((metadata.len(), metadata.modified()?))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn write_database_snapshot(snapshot: &DatabaseSnapshot, destination: &Path) -> io::Result<()> {
    remove_sidecars(destination);
    if let Some(log) = &snapshot.write_ahead_log {
        write_atomic(&database_write_ahead_log(destination), log)?;
    }
    write_atomic(destination, &snapshot.database)
}

fn remove_sidecars(database: &Path) {
    for sidecar in database_sidecars(database) {
        let _ = fs::remove_file(sidecar);
    }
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
