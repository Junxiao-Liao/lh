use std::path::{Component, Path};

use rusqlite::{Connection, OptionalExtension, params};

use super::{ArtifactId, ArtifactRecord, StoreError, error};

pub(super) fn record(
    connection: &Connection,
    database: &Path,
    artifact: &ArtifactRecord,
) -> Result<(), StoreError> {
    validate_path(&artifact.path)?;
    connection
        .execute(
            "INSERT INTO artifact (artifact_id, path, byte_count, created_at_ms)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                artifact.id,
                artifact.path,
                artifact.byte_count,
                artifact.created_at
            ],
        )
        .map_err(error::failure(
            database,
            format!("record artifact {:?}", artifact.id),
        ))?;
    Ok(())
}

pub(super) fn read(
    connection: &Connection,
    database: &Path,
    id: &ArtifactId,
) -> Result<Option<ArtifactRecord>, StoreError> {
    connection
        .query_row(
            "SELECT artifact_id, path, byte_count, created_at_ms FROM artifact WHERE artifact_id = ?1",
            [id],
            artifact_row,
        )
        .optional()
        .map_err(error::failure(database, format!("read artifact {id:?}")))
}

fn validate_path(path: &str) -> Result<(), StoreError> {
    if path.contains(['\\', '\0'])
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || !Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err(StoreError::InvalidArtifactPath(path.into()));
    }
    Ok(())
}

fn artifact_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ArtifactRecord> {
    Ok(ArtifactRecord {
        id: row.get(0)?,
        path: row.get(1)?,
        byte_count: row.get(2)?,
        created_at: row.get(3)?,
    })
}
