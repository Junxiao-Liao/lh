use rusqlite::{Connection, OptionalExtension, params};

use super::types::{OutputFile, OutputFileId};

pub(crate) fn record(connection: &Connection, output: &OutputFile) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO output_file (output_file_id, path, byte_count, created_at_ms)
             VALUES (?1, ?2, ?3, ?4)",
        params![output.id, output.path, output.byte_count, output.created_at],
    )?;
    Ok(())
}

pub(crate) fn read(
    connection: &Connection,
    id: &OutputFileId,
) -> rusqlite::Result<Option<OutputFile>> {
    connection
        .query_row(
            "SELECT output_file_id, path, byte_count, created_at_ms
             FROM output_file WHERE output_file_id = ?1",
            [id],
            output_row,
        )
        .optional()
}

fn output_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<OutputFile> {
    Ok(OutputFile {
        id: row.get(0)?,
        path: row.get(1)?,
        byte_count: row.get(2)?,
        created_at: row.get(3)?,
    })
}
