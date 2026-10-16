use std::{num::NonZeroU16, path::Path};

use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};

use super::{EntryKind, EntryOrdinal, MessageEntry, StoreError, TimestampMs, error};

pub(super) fn append(
    connection: &mut Connection,
    database: &Path,
    kind: EntryKind,
    payload: &str,
    now: TimestampMs,
) -> Result<MessageEntry, StoreError> {
    error::run(
        connection,
        database,
        format!("append {kind:?} entry"),
        |connection| {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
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
        },
    )
}

pub(super) fn read(
    connection: &Connection,
    database: &Path,
    ordinal: EntryOrdinal,
) -> Result<Option<MessageEntry>, StoreError> {
    connection
        .query_row(
            "SELECT ordinal, parent_ordinal, kind, payload, created_at_ms
             FROM message_entry WHERE ordinal = ?1",
            [ordinal],
            entry_row,
        )
        .optional()
        .map_err(error::failure(database, format!("read entry {ordinal:?}")))
}

pub(super) fn page(
    connection: &Connection,
    database: &Path,
    after: Option<EntryOrdinal>,
    limit: NonZeroU16,
) -> Result<Vec<MessageEntry>, StoreError> {
    let error = error::failure(database, format!("page entries after {after:?}"));
    let mut statement = connection
        .prepare(
            "SELECT ordinal, parent_ordinal, kind, payload, created_at_ms
             FROM message_entry WHERE ordinal > ?1 ORDER BY ordinal LIMIT ?2",
        )
        .map_err(&error)?;
    statement
        .query_map(
            params![after.unwrap_or(EntryOrdinal(0)), limit.get()],
            entry_row,
        )
        .map_err(&error)?
        .collect::<rusqlite::Result<_>>()
        .map_err(&error)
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
