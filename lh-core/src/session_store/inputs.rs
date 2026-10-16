use std::{num::NonZeroU16, path::Path};

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{AdmissionSeq, DurableInput, EntryOrdinal, InputState, StoreError, TimestampMs, error};

pub(super) fn admit(
    connection: &Connection,
    database: &Path,
    payload: &str,
    now: TimestampMs,
) -> Result<DurableInput, StoreError> {
    connection
        .query_row(
            "INSERT INTO durable_input (payload, admitted_at_ms) VALUES (?1, ?2)
             RETURNING admission_seq, payload, admitted_at_ms, delivered_to, delivered_at_ms",
            params![payload, now],
            input_row,
        )
        .map_err(error::failure(database, "admit input"))
}

pub(super) fn deliver(
    connection: &Connection,
    database: &Path,
    sequence: AdmissionSeq,
    entry: EntryOrdinal,
    now: TimestampMs,
) -> Result<DurableInput, StoreError> {
    connection
        .query_row(
            "UPDATE durable_input SET delivered_to = ?1, delivered_at_ms = ?2
             WHERE admission_seq = ?3 AND delivered_to IS NULL
             RETURNING admission_seq, payload, admitted_at_ms, delivered_to, delivered_at_ms",
            params![entry, now, sequence],
            input_row,
        )
        .optional()
        .map_err(error::failure(
            database,
            format!("deliver admitted input {sequence:?} to entry {entry:?}"),
        ))?
        .ok_or(StoreError::InputNotPending { sequence })
}

pub(super) fn read(
    connection: &Connection,
    database: &Path,
    sequence: AdmissionSeq,
) -> Result<Option<DurableInput>, StoreError> {
    connection
        .query_row(
            "SELECT admission_seq, payload, admitted_at_ms, delivered_to, delivered_at_ms
             FROM durable_input WHERE admission_seq = ?1",
            [sequence],
            input_row,
        )
        .optional()
        .map_err(error::failure(
            database,
            format!("read admitted input {sequence:?}"),
        ))
}

pub(super) fn pending(
    connection: &Connection,
    database: &Path,
    after: Option<AdmissionSeq>,
    limit: NonZeroU16,
) -> Result<Vec<DurableInput>, StoreError> {
    let error = error::failure(database, format!("page pending inputs after {after:?}"));
    let mut statement = connection
        .prepare(
            "SELECT admission_seq, payload, admitted_at_ms, delivered_to, delivered_at_ms
             FROM durable_input WHERE delivered_to IS NULL AND admission_seq > ?1
             ORDER BY admission_seq LIMIT ?2",
        )
        .map_err(&error)?;
    statement
        .query_map(
            params![after.unwrap_or(AdmissionSeq(0)), limit.get()],
            input_row,
        )
        .map_err(&error)?
        .collect::<rusqlite::Result<_>>()
        .map_err(&error)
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
