use std::{
    error::Error,
    fmt,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, OpenFlags, Row, params, types::Type};
use rust_i18n::t;

use crate::{
    project_state::project_config_database,
    session_store::{GrantColumns, GrantId, GrantKind, GrantRow, TimestampMs},
};

use super::strings::{
    OPERATION_INITIALIZE, OPERATION_LIST_GRANTS, OPERATION_OPEN, OPERATION_RECORD_GRANT,
    OPERATION_REVOKE_GRANT, PROJECT_GRANT_DATABASE, PROJECT_GRANT_UNAVAILABLE,
    PROJECT_GRANT_UNEXPECTED_SCHEMA,
};

const SCHEMA: &str = include_str!("../../../schema/project_config.sql");

pub struct ProjectGrantStore {
    database: PathBuf,
    connection: Option<Connection>,
}

impl ProjectGrantStore {
    pub fn new(workspace_root: &Path) -> Self {
        Self {
            database: project_config_database(workspace_root),
            connection: None,
        }
    }

    pub fn database(&self) -> &Path {
        &self.database
    }

    pub fn grants(&mut self) -> Result<Vec<GrantRow>, ProjectGrantError> {
        if !self.database.exists() {
            return Ok(Vec::new());
        }
        let database = self.database.clone();
        let connection = self.connection()?;
        list(connection, &database)
    }

    pub fn record(
        &mut self,
        columns: &GrantColumns,
        now: TimestampMs,
    ) -> Result<GrantRow, ProjectGrantError> {
        let database = self.database.clone();
        let connection = self.connection()?;
        insert(connection, columns, now, &database)
    }

    pub fn revoke(&mut self, id: GrantId) -> Result<(), ProjectGrantError> {
        if !self.database.exists() {
            return Ok(());
        }
        let database = self.database.clone();
        let connection = self.connection()?;
        revoke(connection, id, &database)
    }

    fn connection(&mut self) -> Result<&Connection, ProjectGrantError> {
        if self.connection.is_none() {
            let mut connection = Connection::open_with_flags(
                &self.database,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
            )
            .map_err(|source| database_error(&self.database, OPERATION_OPEN, source))?;
            ensure_schema(&mut connection, &self.database)?;
            self.connection = Some(connection);
        }
        self.connection
            .as_ref()
            .ok_or_else(|| ProjectGrantError::Unavailable {
                path: self.database.clone(),
            })
    }
}

#[derive(Debug)]
pub enum ProjectGrantError {
    Database {
        path: PathBuf,
        operation: String,
        source: rusqlite::Error,
    },
    UnexpectedSchema {
        path: PathBuf,
    },
    Unavailable {
        path: PathBuf,
    },
}

impl fmt::Display for ProjectGrantError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database {
                path,
                operation,
                source,
            } => write!(
                formatter,
                "{}",
                t!(
                    PROJECT_GRANT_DATABASE,
                    path = path.display(),
                    operation = operation.as_str(),
                    source = source
                )
            ),
            Self::UnexpectedSchema { path } => write!(
                formatter,
                "{}",
                t!(PROJECT_GRANT_UNEXPECTED_SCHEMA, path = path.display())
            ),
            Self::Unavailable { path } => write!(
                formatter,
                "{}",
                t!(PROJECT_GRANT_UNAVAILABLE, path = path.display())
            ),
        }
    }
}

impl Error for ProjectGrantError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database { source, .. } => Some(source),
            Self::UnexpectedSchema { .. } | Self::Unavailable { .. } => None,
        }
    }
}

fn ensure_schema(connection: &mut Connection, path: &Path) -> Result<(), ProjectGrantError> {
    let table_count: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM sqlite_schema
             WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
            [],
            |row| row.get(0),
        )
        .map_err(|source| database_error(path, OPERATION_INITIALIZE, source))?;
    if table_count == 0 {
        connection
            .execute_batch(SCHEMA)
            .map_err(|source| database_error(path, OPERATION_INITIALIZE, source))?;
        return Ok(());
    }
    let present: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM sqlite_schema WHERE type = 'table' AND name = 'project_grant'",
            [],
            |row| row.get(0),
        )
        .map_err(|source| database_error(path, OPERATION_INITIALIZE, source))?;
    if present == 0 {
        return Err(ProjectGrantError::UnexpectedSchema {
            path: path.to_path_buf(),
        });
    }
    Ok(())
}

fn list(connection: &Connection, path: &Path) -> Result<Vec<GrantRow>, ProjectGrantError> {
    let mut statement = connection
        .prepare(
            "SELECT grant_id, kind, program, argument_prefix, path_scope, host, created_at_ms
             FROM project_grant ORDER BY grant_id",
        )
        .map_err(|source| database_error(path, OPERATION_LIST_GRANTS, source))?;
    statement
        .query_map([], grant_row)
        .map_err(|source| database_error(path, OPERATION_LIST_GRANTS, source))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|source| database_error(path, OPERATION_LIST_GRANTS, source))
}

fn insert(
    connection: &Connection,
    columns: &GrantColumns,
    now: TimestampMs,
    path: &Path,
) -> Result<GrantRow, ProjectGrantError> {
    connection
        .execute(
            "INSERT OR IGNORE INTO project_grant
                 (kind, program, argument_prefix, path_scope, host, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                columns.kind.as_str(),
                columns.program,
                columns.argument_prefix,
                columns.path_scope,
                columns.host,
                now
            ],
        )
        .map_err(|source| database_error(path, OPERATION_RECORD_GRANT, source))?;
    connection
        .query_row(
            "SELECT grant_id, kind, program, argument_prefix, path_scope, host, created_at_ms
             FROM project_grant
             WHERE kind = ?1
               AND IFNULL(program, '') = IFNULL(?2, '')
               AND IFNULL(argument_prefix, '') = IFNULL(?3, '')
               AND IFNULL(path_scope, '') = IFNULL(?4, '')
               AND IFNULL(host, '') = IFNULL(?5, '')",
            params![
                columns.kind.as_str(),
                columns.program,
                columns.argument_prefix,
                columns.path_scope,
                columns.host
            ],
            grant_row,
        )
        .map_err(|source| database_error(path, OPERATION_RECORD_GRANT, source))
}

fn revoke(connection: &Connection, id: GrantId, path: &Path) -> Result<(), ProjectGrantError> {
    connection
        .execute("DELETE FROM project_grant WHERE grant_id = ?1", [id])
        .map_err(|source| database_error(path, OPERATION_REVOKE_GRANT, source))?;
    Ok(())
}

fn grant_row(row: &Row<'_>) -> rusqlite::Result<GrantRow> {
    let kind: String = row.get(1)?;
    let kind = GrantKind::parse(&kind)
        .ok_or_else(|| rusqlite::Error::InvalidColumnType(1, "kind".into(), Type::Text))?;
    Ok(GrantRow {
        id: row.get(0)?,
        columns: GrantColumns {
            kind,
            program: row.get(2)?,
            argument_prefix: row.get(3)?,
            path_scope: row.get(4)?,
            host: row.get(5)?,
        },
        created_at: row.get(6)?,
    })
}

fn database_error(path: &Path, operation: &str, source: rusqlite::Error) -> ProjectGrantError {
    ProjectGrantError::Database {
        path: path.to_path_buf(),
        operation: t!(operation).to_string(),
        source,
    }
}
