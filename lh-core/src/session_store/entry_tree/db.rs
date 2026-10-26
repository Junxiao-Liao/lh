use std::num::NonZeroU16;

use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};

use super::super::TimestampMs;
use super::types::{EntryKind, EntryOrdinal, MessageEntry};

pub(crate) fn append(
    connection: &mut Connection,
    kind: EntryKind,
    payload: &str,
    now: TimestampMs,
) -> rusqlite::Result<MessageEntry> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let entry = transaction.query_row(
        "INSERT INTO message_entry (parent_ordinal, kind, payload, created_at_ms)
             SELECT active_leaf, ?1, ?2, ?3 FROM session_metadata
             RETURNING ordinal, parent_ordinal, kind, payload, created_at_ms",
        params![kind, payload, now],
        entry_row,
    )?;
    transaction.execute(
        "UPDATE session_metadata SET active_leaf = ?1, updated_at_ms = ?2",
        params![entry.ordinal, now],
    )?;
    transaction.commit()?;
    Ok(entry)
}

pub(crate) fn read(
    connection: &Connection,
    ordinal: EntryOrdinal,
) -> rusqlite::Result<Option<MessageEntry>> {
    connection
        .query_row(
            "SELECT ordinal, parent_ordinal, kind, payload, created_at_ms
             FROM message_entry WHERE ordinal = ?1",
            [ordinal],
            entry_row,
        )
        .optional()
}

pub(crate) fn page(
    connection: &Connection,
    after: Option<EntryOrdinal>,
    limit: NonZeroU16,
) -> rusqlite::Result<Vec<MessageEntry>> {
    let mut statement = connection.prepare(
        "SELECT ordinal, parent_ordinal, kind, payload, created_at_ms
             FROM message_entry WHERE ordinal > ?1 ORDER BY ordinal LIMIT ?2",
    )?;
    statement
        .query_map(
            params![after.unwrap_or(EntryOrdinal(0)), limit.get()],
            entry_row,
        )?
        .collect()
}

fn entry_row(row: &Row<'_>) -> rusqlite::Result<MessageEntry> {
    Ok(MessageEntry {
        ordinal: row.get(0)?,
        parent: row.get(1)?,
        kind: row.get(2)?,
        payload: row.get(3)?,
        created_at: row.get(4)?,
    })
}
