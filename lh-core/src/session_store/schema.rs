use rusqlite::{Connection, TransactionBehavior, params};

use super::{TimestampMs, metadata::SessionId};

const SCHEMA: &str = include_str!("../../schema/session_records.sql");
const TABLES: [&str; 7] = [
    "message_entry",
    "session_metadata",
    "durable_input",
    "live_context",
    "output_file",
    "session_grant",
    "approval_decision",
];

pub(super) enum Recognition {
    Initialized,
    Existing { session_id: String },
    Foreign,
}

pub(super) fn ensure(
    connection: &mut Connection,
    id: &SessionId,
    now: TimestampMs,
) -> rusqlite::Result<Recognition> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let table_count: i64 = transaction.query_row(
        "SELECT COUNT(*) FROM sqlite_schema
         WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        [],
        |row| row.get(0),
    )?;
    let recognition = if table_count == 0 {
        transaction.execute_batch(SCHEMA)?;
        transaction.execute(
            "INSERT INTO session_metadata (session_id, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?2)",
            params![id, now],
        )?;
        Recognition::Initialized
    } else {
        let mut known = true;
        for table in TABLES {
            let present: i64 = transaction.query_row(
                "SELECT COUNT(*) FROM sqlite_schema WHERE type = 'table' AND name = ?1",
                [table],
                |row| row.get(0),
            )?;
            if present == 0 {
                known = false;
                break;
            }
        }
        if known {
            let session_id: String =
                transaction.query_row("SELECT session_id FROM session_metadata", [], |row| {
                    row.get(0)
                })?;
            Recognition::Existing { session_id }
        } else {
            Recognition::Foreign
        }
    };
    transaction.commit()?;
    Ok(recognition)
}
