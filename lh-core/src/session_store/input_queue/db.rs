use std::num::NonZeroU16;

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::super::{EntryOrdinal, TimestampMs};
use super::types::{AdmissionSeq, DurableInput, InputState};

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
