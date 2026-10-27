use std::num::NonZeroU16;

use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};

use super::super::{EntryKind, EntryOrdinal, MessageEntry, TimestampMs};
use super::types::{AdmissionSeq, ClaimedInput, DurableInput, InputState};

pub(crate) fn admit(
    connection: &Connection,
    payload: &str,
    now: TimestampMs,
) -> rusqlite::Result<DurableInput> {
    connection.query_row(
        "INSERT INTO durable_input (payload, admitted_at_ms) VALUES (?1, ?2)
             RETURNING admission_seq, payload, admitted_at_ms, delivered_to, delivered_at_ms",
        params![payload, now],
        input_row,
    )
}

pub(crate) fn deliver(
    connection: &Connection,
    sequence: AdmissionSeq,
    entry: EntryOrdinal,
    now: TimestampMs,
) -> rusqlite::Result<Option<DurableInput>> {
    connection
        .query_row(
            "UPDATE durable_input SET delivered_to = ?1, delivered_at_ms = ?2
             WHERE admission_seq = ?3 AND delivered_to IS NULL
             RETURNING admission_seq, payload, admitted_at_ms, delivered_to, delivered_at_ms",
            params![entry, now, sequence],
            input_row,
        )
        .optional()
}

pub(crate) fn read(
    connection: &Connection,
    sequence: AdmissionSeq,
) -> rusqlite::Result<Option<DurableInput>> {
    connection
        .query_row(
            "SELECT admission_seq, payload, admitted_at_ms, delivered_to, delivered_at_ms
             FROM durable_input WHERE admission_seq = ?1",
            [sequence],
            input_row,
        )
        .optional()
}

pub(crate) fn pending(
    connection: &Connection,
    after: Option<AdmissionSeq>,
    limit: NonZeroU16,
) -> rusqlite::Result<Vec<DurableInput>> {
    let mut statement = connection.prepare(
        "SELECT admission_seq, payload, admitted_at_ms, delivered_to, delivered_at_ms
             FROM durable_input WHERE delivered_to IS NULL AND admission_seq > ?1
             ORDER BY admission_seq LIMIT ?2",
    )?;
    statement
        .query_map(
            params![after.unwrap_or(AdmissionSeq(0)), limit.get()],
            input_row,
        )?
        .collect()
}

pub(crate) fn claim(
    connection: &mut Connection,
    now: TimestampMs,
) -> rusqlite::Result<Vec<ClaimedInput>> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let pending = {
        let mut statement = transaction.prepare(
            "SELECT admission_seq, payload, admitted_at_ms FROM durable_input
             WHERE delivered_to IS NULL ORDER BY admission_seq",
        )?;
        statement
            .query_map([], pending_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut claimed = Vec::new();
    for (payload, sequence) in pending {
        let entry = transaction.query_row(
            "INSERT INTO message_entry (parent_ordinal, kind, payload, created_at_ms)
             SELECT active_leaf, ?1, ?2, ?3 FROM session_metadata
             RETURNING ordinal, parent_ordinal, kind, payload, created_at_ms",
            params![EntryKind::UserMessage, payload, now],
            entry_row,
        )?;
        transaction.execute(
            "UPDATE session_metadata SET active_leaf = ?1, updated_at_ms = ?2",
            params![entry.ordinal, now],
        )?;
        let input = transaction.query_row(
            "UPDATE durable_input SET delivered_to = ?1, delivered_at_ms = ?2
             WHERE admission_seq = ?3 AND delivered_to IS NULL
             RETURNING admission_seq, payload, admitted_at_ms, delivered_to, delivered_at_ms",
            params![entry.ordinal, now, sequence],
            input_row,
        )?;
        claimed.push(ClaimedInput { input, entry });
    }
    transaction.commit()?;
    Ok(claimed)
}

fn pending_row(row: &Row<'_>) -> rusqlite::Result<(String, AdmissionSeq)> {
    Ok((row.get(1)?, row.get(0)?))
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

fn input_row(row: &Row<'_>) -> rusqlite::Result<DurableInput> {
    let entry: Option<EntryOrdinal> = row.get(3)?;
    Ok(DurableInput {
        sequence: row.get(0)?,
        payload: row.get(1)?,
        admitted_at: row.get(2)?,
        state: match entry {
            None => InputState::Admitted,
            Some(entry) => InputState::Delivered {
                entry,
                at: row.get(4)?,
            },
        },
    })
}
