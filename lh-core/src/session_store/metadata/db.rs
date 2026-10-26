use rusqlite::{Connection, Row, params};

use super::super::{EntryOrdinal, TimestampMs};
use super::types::SessionMetadata;

pub(crate) fn read(connection: &Connection) -> rusqlite::Result<SessionMetadata> {
    connection.query_row(
        "SELECT session_id, title, active_leaf, created_at_ms, updated_at_ms FROM session_metadata",
        [],
        metadata_row,
    )
}

pub(crate) fn set_title(
    connection: &Connection,
    title: &str,
    now: TimestampMs,
) -> rusqlite::Result<()> {
    connection.query_row(
        "UPDATE session_metadata SET title = ?1, updated_at_ms = ?2 RETURNING session_id",
        params![title, now],
        |_| Ok(()),
    )
}

pub(crate) fn set_active_leaf(
    connection: &Connection,
    leaf: Option<EntryOrdinal>,
    now: TimestampMs,
) -> rusqlite::Result<()> {
    connection.query_row(
        "UPDATE session_metadata SET active_leaf = ?1, updated_at_ms = ?2 RETURNING session_id",
        params![leaf, now],
        |_| Ok(()),
    )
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
