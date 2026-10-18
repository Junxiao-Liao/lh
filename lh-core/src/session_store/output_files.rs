use std::path::{Component, Path};

use rusqlite::{Connection, OptionalExtension, params};

use super::{OutputFile, OutputFileId, StoreError, error};

pub(super) fn record(
    connection: &Connection,
    database: &Path,
    output: &OutputFile,
) -> Result<(), StoreError> {
    validate_path(&output.path)?;
    connection
        .execute(
            "INSERT INTO output_file (output_file_id, path, byte_count, created_at_ms)
             VALUES (?1, ?2, ?3, ?4)",
            params![output.id, output.path, output.byte_count, output.created_at],
        )
        .map_err(error::failure(
            database,
            format!("record output file {:?}", output.id),
        ))?;
    Ok(())
}

pub(super) fn read(
    connection: &Connection,
    database: &Path,
    id: &OutputFileId,
) -> Result<Option<OutputFile>, StoreError> {
    connection
        .query_row(
            "SELECT output_file_id, path, byte_count, created_at_ms
             FROM output_file WHERE output_file_id = ?1",
            [id],
            output_row,
        )
        .optional()
        .map_err(error::failure(database, format!("read output file {id:?}")))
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
        return Err(StoreError::InvalidOutputPath(path.into()));
    }
    Ok(())
}

fn output_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<OutputFile> {
    Ok(OutputFile {
        id: row.get(0)?,
        path: row.get(1)?,
        byte_count: row.get(2)?,
        created_at: row.get(3)?,
    })
}
