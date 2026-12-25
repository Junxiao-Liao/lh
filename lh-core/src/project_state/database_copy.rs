use std::{fs, io, path::Path, time::SystemTime};

use super::{
    atomic_write::write_atomic,
    database_files::{database_sidecars, database_write_ahead_log},
};

const SNAPSHOT_ATTEMPTS: usize = 5;

struct DatabaseSnapshot {
    database: Vec<u8>,
    write_ahead_log: Option<Vec<u8>>,
}

pub(crate) fn copy_database(source: &Path, destination: &Path) -> io::Result<()> {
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
