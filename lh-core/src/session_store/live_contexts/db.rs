use rusqlite::{Connection, OptionalExtension, Row, params};

use super::super::{EntryOrdinal, TimestampMs};
use super::types::{ContextReason, ContextSeq, LiveContext};

pub(crate) fn start(
    connection: &Connection,
    entry: EntryOrdinal,
    reason: ContextReason,
    now: TimestampMs,
) -> rusqlite::Result<LiveContext> {
    connection.query_row(
        "INSERT INTO live_context (start_entry, reason, started_at_ms) VALUES (?1, ?2, ?3)
             RETURNING context_seq, start_entry, reason, started_at_ms, completed_at_ms",
        params![entry, reason, now],
        context_row,
    )
}

pub(crate) fn complete(
    connection: &Connection,
    sequence: ContextSeq,
    now: TimestampMs,
) -> rusqlite::Result<Option<LiveContext>> {
    connection
        .query_row(
            "UPDATE live_context SET completed_at_ms = ?1
             WHERE context_seq = ?2 AND completed_at_ms IS NULL
             RETURNING context_seq, start_entry, reason, started_at_ms, completed_at_ms",
            params![now, sequence],
            context_row,
        )
        .optional()
}

pub(crate) fn read(
    connection: &Connection,
    sequence: ContextSeq,
) -> rusqlite::Result<Option<LiveContext>> {
    connection
        .query_row(
            "SELECT context_seq, start_entry, reason, started_at_ms, completed_at_ms
             FROM live_context WHERE context_seq = ?1",
            [sequence],
            context_row,
        )
        .optional()
}

pub(crate) fn open(connection: &Connection) -> rusqlite::Result<Option<LiveContext>> {
    connection
        .query_row(
            "SELECT context_seq, start_entry, reason, started_at_ms, completed_at_ms
             FROM live_context WHERE completed_at_ms IS NULL
             ORDER BY context_seq DESC LIMIT 1",
            [],
            context_row,
        )
        .optional()
}

fn context_row(row: &Row<'_>) -> rusqlite::Result<LiveContext> {
    Ok(LiveContext {
        sequence: row.get(0)?,
        start_entry: row.get(1)?,
        reason: row.get(2)?,
        started_at: row.get(3)?,
        completed_at: row.get(4)?,
    })
}
