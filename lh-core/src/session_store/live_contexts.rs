use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{ContextReason, ContextSeq, EntryOrdinal, LiveContext, StoreError, TimestampMs, error};

pub(super) fn start(
    connection: &Connection,
    database: &Path,
    entry: EntryOrdinal,
    reason: ContextReason,
    now: TimestampMs,
) -> Result<LiveContext, StoreError> {
    connection
        .query_row(
            "INSERT INTO live_context (start_entry, reason, started_at_ms) VALUES (?1, ?2, ?3)
             RETURNING context_seq, start_entry, reason, started_at_ms, completed_at_ms",
            params![entry, reason, now],
            context_row,
        )
        .map_err(error::failure(
            database,
            format!("start {reason:?} live context at entry {entry:?}"),
        ))
}

pub(super) fn complete(
    connection: &Connection,
    database: &Path,
    sequence: ContextSeq,
    now: TimestampMs,
) -> Result<LiveContext, StoreError> {
    connection
        .query_row(
            "UPDATE live_context SET completed_at_ms = ?1
             WHERE context_seq = ?2 AND completed_at_ms IS NULL
             RETURNING context_seq, start_entry, reason, started_at_ms, completed_at_ms",
            params![now, sequence],
            context_row,
        )
        .optional()
        .map_err(error::failure(
            database,
            format!("complete live context {sequence:?}"),
        ))?
        .ok_or(StoreError::ContextNotOpen { sequence })
}

pub(super) fn read(
    connection: &Connection,
    database: &Path,
    sequence: ContextSeq,
) -> Result<Option<LiveContext>, StoreError> {
    connection
        .query_row(
            "SELECT context_seq, start_entry, reason, started_at_ms, completed_at_ms
             FROM live_context WHERE context_seq = ?1",
            [sequence],
            context_row,
        )
        .optional()
        .map_err(error::failure(
            database,
            format!("read live context {sequence:?}"),
        ))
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
