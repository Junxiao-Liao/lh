use std::{
    error::Error,
    fmt,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, Error as SqlError};

use super::records::{AdmissionSeq, EpochSeq};

#[derive(Debug)]
pub enum StoreError {
    InvalidId(String),
    InvalidArtifactPath(String),
    InvalidTitle,
    InputNotPending {
        sequence: AdmissionSeq,
    },
    EpochNotOpen {
        sequence: EpochSeq,
    },
    NewerSchema {
        path: PathBuf,
        found: i64,
        supported: i64,
    },
    SessionMismatch {
        path: PathBuf,
        expected: String,
        found: String,
    },
    Database {
        path: PathBuf,
        operation: String,
        source: SqlError,
    },
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId(id) => write!(
                f,
                "invalid record id {id:?}: expected 1–128 ASCII letters, digits, hyphens or underscores"
            ),
            Self::InvalidArtifactPath(path) => write!(
                f,
                "invalid artifact path {path:?}: expected a normalized relative path with slash separators and no NUL bytes"
            ),
            Self::InvalidTitle => write!(f, "invalid session title: titles must not be empty"),
            Self::InputNotPending { sequence } => write!(
                f,
                "admitted input {} is not pending: unknown or already delivered",
                sequence.0
            ),
            Self::EpochNotOpen { sequence } => write!(
                f,
                "context epoch {} is not open: unknown or already completed",
                sequence.0
            ),
            Self::NewerSchema {
                path,
                found,
                supported,
            } => write!(
                f,
                "open {}: schema {found} is newer than supported schema {supported}",
                path.display()
            ),
            Self::SessionMismatch {
                path,
                expected,
                found,
            } => write!(
                f,
                "open {}: expected session {expected:?}, found {found:?}",
                path.display()
            ),
            Self::Database {
                path,
                operation,
                source,
            } => write!(f, "{operation} in {}: {source}", path.display()),
        }
    }
}

impl Error for StoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database { source, .. } => Some(source),
            _ => None,
        }
    }
}

pub(super) fn failure(
    path: &Path,
    operation: impl Into<String>,
) -> impl Fn(SqlError) -> StoreError {
    let path = path.to_path_buf();
    let operation = operation.into();
    move |source| StoreError::Database {
        path: path.clone(),
        operation: operation.clone(),
        source,
    }
}

pub(super) fn run<T>(
    connection: &mut Connection,
    database: &Path,
    operation: impl Into<String>,
    action: impl FnOnce(&mut Connection) -> Result<T, SqlError>,
) -> Result<T, StoreError> {
    action(connection).map_err(failure(database, operation))
}
