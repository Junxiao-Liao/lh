mod migrations;
mod sql;

use std::{collections::HashSet, path::Path};

use rust_i18n::t;

use crate::store::{
    DatabaseError,
    connect::{begin_write_tx, failure},
};

use self::{
    migrations::apply_migrations,
    sql::{execute, table_exists, value_as_i64, value_as_string},
};

pub(crate) const SCHEMA_VERSION: i64 = 5;

pub(super) const CREATE_EXTENSION_STATE_SQL: &str = "CREATE TABLE IF NOT EXISTS extension_state (ext_name TEXT PRIMARY KEY NOT NULL, enabled INTEGER NOT NULL, source_kind TEXT NOT NULL, updated_at_ms INTEGER NOT NULL)";
pub(super) const CREATE_MCP_SERVERS_SQL: &str = "CREATE TABLE IF NOT EXISTS mcp_servers (name TEXT PRIMARY KEY NOT NULL, transport TEXT NOT NULL, command TEXT, args_json TEXT, env_json TEXT, cwd TEXT, url TEXT, headers_json TEXT, enabled INTEGER NOT NULL, idle_timeout_secs INTEGER NOT NULL, description TEXT, updated_at_ms INTEGER NOT NULL)";
pub(super) const CREATE_SESSION_GOAL_SQL: &str = "CREATE TABLE IF NOT EXISTS session_goal (id INTEGER PRIMARY KEY NOT NULL, objective TEXT NOT NULL, status TEXT NOT NULL, criteria TEXT NOT NULL, progress_note TEXT NOT NULL, turns INTEGER NOT NULL, max_turns INTEGER NOT NULL, turns_without_progress INTEGER NOT NULL, max_turns_without_progress INTEGER NOT NULL, started_at_ms INTEGER NOT NULL, updated_at_ms INTEGER NOT NULL)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DbSchemaKind {
    Project,
    User,
    Auth,
    Session,
}

pub(crate) async fn read_user_version(
    db: &mut toasty::Db,
    path: &Path,
    operation: &str,
) -> Result<i64, DatabaseError> {
    let rows = toasty::sql::query("PRAGMA user_version")
        .exec(db)
        .await
        .map_err(failure::<DatabaseError>(path, operation))?;
    let version = rows
        .first()
        .and_then(|row| row.as_record())
        .and_then(|record| record.fields.first())
        .and_then(value_as_i64)
        .unwrap_or(0);
    Ok(version)
}

pub(crate) async fn ensure_schema_version(
    db: &mut toasty::Db,
    path: &Path,
    operation: &str,
    kind: DbSchemaKind,
) -> Result<bool, DatabaseError> {
    let version = read_user_version(db, path, operation).await?;
    if version > SCHEMA_VERSION {
        return Err(DatabaseError::UnsupportedSchemaVersion {
            path: path.to_path_buf(),
            found: version,
            supported: SCHEMA_VERSION,
        });
    }
    if version == SCHEMA_VERSION {
        if matches!(kind, DbSchemaKind::Project | DbSchemaKind::User) {
            let mut tx = begin_write_tx(db)
                .await
                .map_err(failure::<DatabaseError>(path, operation))?;
            let result = async {
                if !table_exists(&mut tx, "extension_state").await? {
                    execute(&mut tx, CREATE_EXTENSION_STATE_SQL).await?;
                }
                if !table_exists(&mut tx, "mcp_servers").await? {
                    execute(&mut tx, CREATE_MCP_SERVERS_SQL).await?;
                }
                Ok::<(), toasty::Error>(())
            }
            .await;
            if let Err(error) = result {
                let _ = tx.rollback().await;
                return Err(failure::<DatabaseError>(path, operation)(error));
            }
            tx.commit()
                .await
                .map_err(failure::<DatabaseError>(path, operation))?;
        }
        return Ok(false);
    }
    if version == 0 {
        ensure_initial_schema_tables(db, path, operation).await?;
        let mut tx = begin_write_tx(db)
            .await
            .map_err(failure::<DatabaseError>(path, operation))?;
        let result = async {
            if matches!(kind, DbSchemaKind::Project | DbSchemaKind::User) {
                execute(&mut tx, CREATE_EXTENSION_STATE_SQL).await?;
                execute(&mut tx, CREATE_MCP_SERVERS_SQL).await?;
            }
            execute(&mut tx, &format!("PRAGMA user_version = {SCHEMA_VERSION}")).await
        }
        .await;
        if let Err(error) = result {
            let _ = tx.rollback().await;
            return Err(failure::<DatabaseError>(path, operation)(error));
        }
        tx.commit()
            .await
            .map_err(failure::<DatabaseError>(path, operation))?;
        return Ok(true);
    }
    apply_migrations(db, path, operation, version, kind).await?;
    Ok(false)
}

pub(crate) async fn ensure_initial_schema_tables(
    db: &mut toasty::Db,
    path: &Path,
    operation: &str,
) -> Result<(), DatabaseError> {
    let rows = toasty::sql::query("SELECT name FROM sqlite_master WHERE type = 'table'")
        .exec(db)
        .await
        .map_err(failure::<DatabaseError>(path, operation))?;
    let existing: HashSet<String> = rows
        .iter()
        .filter_map(|row| row.as_record())
        .filter_map(|record| record.fields.first())
        .filter_map(value_as_string)
        .filter(|name| !name.starts_with("sqlite_") && !name.starts_with("__toasty_"))
        .collect();
    if existing.is_empty() {
        let _ = toasty::sql::query("PRAGMA auto_vacuum = INCREMENTAL")
            .exec(db)
            .await;
        db.push_schema()
            .await
            .map_err(failure::<DatabaseError>(path, operation))?;
        return Ok(());
    }
    let expected: Vec<String> = db
        .schema()
        .db
        .tables
        .iter()
        .map(|table| table.name.clone())
        .collect();
    for table in expected {
        if !existing.contains(&table) {
            let message = t!(
                super::strings::INCOMPLETE_SCHEMA,
                path = path.display().to_string(),
                table = table.as_str()
            )
            .to_string();
            return Err(DatabaseError::Database {
                path: path.to_path_buf(),
                operation: operation.to_owned(),
                source: toasty::Error::from_args(format_args!("{message}")),
            });
        }
    }
    Ok(())
}
