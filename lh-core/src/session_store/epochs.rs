use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{ContextEpoch, EntryOrdinal, EpochReason, EpochSeq, StoreError, TimestampMs, error};

pub(super) fn start(
    connection: &Connection,
    database: &Path,
    entry: EntryOrdinal,
    reason: EpochReason,
    now: TimestampMs,
) -> Result<ContextEpoch, StoreError> {
    connection
        .query_row(
            "INSERT INTO context_epoch (start_entry, reason, started_at_ms) VALUES (?1, ?2, ?3)
             RETURNING epoch_seq, start_entry, reason, started_at_ms, completed_at_ms",
            params![entry, reason, now],
            epoch_row,
        )
        .map_err(error::failure(
            database,
            format!("start {reason:?} epoch at entry {entry:?}"),
        ))
}

pub(super) fn complete(
    connection: &Connection,
    database: &Path,
    sequence: EpochSeq,
    now: TimestampMs,
) -> Result<ContextEpoch, StoreError> {
    connection
        .query_row(
            "UPDATE context_epoch SET completed_at_ms = ?1
             WHERE epoch_seq = ?2 AND completed_at_ms IS NULL
             RETURNING epoch_seq, start_entry, reason, started_at_ms, completed_at_ms",
            params![now, sequence],
            epoch_row,
        )
        .optional()
        .map_err(error::failure(
            database,
            format!("complete epoch {sequence:?}"),
        ))?
        .ok_or(StoreError::EpochNotOpen { sequence })
}

pub(super) fn read(
    connection: &Connection,
    database: &Path,
    sequence: EpochSeq,
) -> Result<Option<ContextEpoch>, StoreError> {
    connection
        .query_row(
            "SELECT epoch_seq, start_entry, reason, started_at_ms, completed_at_ms
             FROM context_epoch WHERE epoch_seq = ?1",
            [sequence],
            epoch_row,
        )
        .optional()
        .map_err(error::failure(database, format!("read epoch {sequence:?}")))
}

fn epoch_row(row: &Row<'_>) -> rusqlite::Result<ContextEpoch> {
    Ok(ContextEpoch {
        sequence: row.get(0)?,
        start_entry: row.get(1)?,
        reason: row.get(2)?,
        started_at: row.get(3)?,
        completed_at: row.get(4)?,
    })
}
