use std::path::Path;

use rusqlite::{Connection, Row, params};

use super::{EntryOrdinal, SessionMetadata, StoreError, TimestampMs, error};

pub(super) fn read(
    connection: &Connection,
    database: &Path,
) -> Result<SessionMetadata, StoreError> {
    connection
        .query_row(
            "SELECT session_id, title, active_leaf, created_at_ms, updated_at_ms FROM session_metadata",
            [],
            metadata_row,
        )
        .map_err(error::failure(database, "read metadata"))
}

pub(super) fn set_title(
    connection: &Connection,
    database: &Path,
    title: &str,
    now: TimestampMs,
) -> Result<(), StoreError> {
    if title.is_empty() {
        return Err(StoreError::InvalidTitle);
    }
    connection
        .query_row(
            "UPDATE session_metadata SET title = ?1, updated_at_ms = ?2 RETURNING session_id",
            params![title, now],
            |_| Ok(()),
        )
        .map_err(error::failure(database, "set title"))
}

pub(super) fn set_active_leaf(
    connection: &Connection,
    database: &Path,
    leaf: Option<EntryOrdinal>,
    now: TimestampMs,
) -> Result<(), StoreError> {
    connection
        .query_row(
            "UPDATE session_metadata SET active_leaf = ?1, updated_at_ms = ?2 RETURNING session_id",
            params![leaf, now],
            |_| Ok(()),
        )
        .map_err(error::failure(
            database,
            format!("set active leaf {leaf:?}"),
        ))
}

fn metadata_row(row: &Row<'_>) -> rusqlite::Result<SessionMetadata> {
    Ok(SessionMetadata {
        id: row.get(0)?,
        title: row.get(1)?,
        active_leaf: row.get(2)?,
        created_at: row.get(3)?,
        updated_at: row.get(4)?,
    })
}
