use std::path::Path;

use rusqlite::{Connection, TransactionBehavior, params};

use super::{SessionId, StoreError, TimestampMs, error};

const VERSION: i64 = 1;
const MIGRATIONS: &[(i64, &str)] =
    &[(1, include_str!("../../migrations/0001_session_records.sql"))];

pub(super) fn run(
    connection: &mut Connection,
    database: &Path,
    id: &SessionId,
    now: TimestampMs,
) -> Result<(), StoreError> {
    let version = user_version(connection, database)?;
    check_version(database, version)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error::failure(database, "migrate session"))?;
    let version = user_version(&transaction, database)?;
    check_version(database, version)?;
    apply(&transaction, database, version, id, now)?;
    transaction
        .commit()
        .map_err(error::failure(database, "migrate session"))
}

fn user_version(connection: &Connection, database: &Path) -> Result<i64, StoreError> {
    connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(error::failure(database, "read schema version"))
}

fn check_version(database: &Path, version: i64) -> Result<(), StoreError> {
    if version > VERSION {
        return Err(StoreError::NewerSchema {
            path: database.to_path_buf(),
            found: version,
            supported: VERSION,
        });
    }
    if version < 0 {
        return Err(StoreError::Database {
            path: database.to_path_buf(),
            operation: format!("read schema version {version}"),
            source: rusqlite::Error::InvalidQuery,
        });
    }
    Ok(())
}

fn apply(
    connection: &Connection,
    database: &Path,
    version: i64,
    id: &SessionId,
    now: TimestampMs,
) -> Result<(), StoreError> {
    let error = error::failure(database, "migrate session");
    for (next, sql) in MIGRATIONS.iter().filter(|(next, _)| *next > version) {
        connection.execute_batch(sql).map_err(&error)?;
        connection
            .pragma_update(None, "user_version", next)
            .map_err(&error)?;
    }
    if version == 0 {
        connection
            .execute(
                "INSERT INTO session_metadata (session_id, created_at_ms, updated_at_ms)
                 VALUES (?1, ?2, ?2)",
                params![id, now],
            )
            .map_err(&error)?;
    }
    let found: String = connection
        .query_row("SELECT session_id FROM session_metadata", [], |row| {
            row.get(0)
        })
        .map_err(&error)?;
    if found != id.as_str() {
        return Err(StoreError::SessionMismatch {
            path: database.to_path_buf(),
            expected: id.as_str().into(),
            found,
        });
    }
    Ok(())
}
