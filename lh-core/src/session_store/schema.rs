use std::path::Path;

use rusqlite::{Connection, TransactionBehavior, params};

use super::{SessionId, StoreError, TimestampMs, error};

const SCHEMA: &str = include_str!("../../schema/session_records.sql");
const TABLES: [&str; 5] = [
    "message_entry",
    "session_metadata",
    "durable_input",
    "live_context",
    "output_file",
];

pub(super) fn ensure(
    connection: &mut Connection,
    database: &Path,
    id: &SessionId,
    now: TimestampMs,
) -> Result<(), StoreError> {
    let failure = error::failure(database, "initialize session");
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(&failure)?;
    let table_count: i64 = transaction
        .query_row(
            "SELECT COUNT(*) FROM sqlite_schema
             WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
            [],
            |row| row.get(0),
        )
        .map_err(&failure)?;
    if table_count == 0 {
        transaction.execute_batch(SCHEMA).map_err(&failure)?;
        transaction
            .execute(
                "INSERT INTO session_metadata (session_id, created_at_ms, updated_at_ms)
                 VALUES (?1, ?2, ?2)",
                params![id, now],
            )
            .map_err(&failure)?;
    } else {
        for table in TABLES {
            let present: i64 = transaction
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_schema WHERE type = 'table' AND name = ?1",
                    [table],
                    |row| row.get(0),
                )
                .map_err(&failure)?;
            if present == 0 {
                return Err(StoreError::UnexpectedSchema {
                    path: database.to_path_buf(),
                });
            }
        }
    }
    let found: String = transaction
        .query_row("SELECT session_id FROM session_metadata", [], |row| {
            row.get(0)
        })
        .map_err(&failure)?;
    if found != id.as_str() {
        return Err(StoreError::SessionMismatch {
            path: database.to_path_buf(),
            expected: id.as_str().into(),
            found,
        });
    }
    transaction.commit().map_err(&failure)
}
