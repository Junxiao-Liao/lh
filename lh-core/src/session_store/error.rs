use std::{error::Error, fmt, path::PathBuf};

use rusqlite::Error as SqlError;

use super::{input_queue::AdmissionSeq, live_contexts::ContextSeq};

#[derive(Debug)]
pub enum StoreError {
    InvalidId(String),
    InvalidOutputPath(String),
    InvalidTitle,
    InputNotPending {
        sequence: AdmissionSeq,
    },
    ContextNotOpen {
        sequence: ContextSeq,
    },
    UnexpectedSchema {
        path: PathBuf,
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
            Self::InvalidOutputPath(path) => write!(
                f,
                "invalid output path {path:?}: expected a normalized relative path with slash separators and no NUL bytes"
            ),
            Self::InvalidTitle => write!(f, "invalid session title: titles must not be empty"),
            Self::InputNotPending { sequence } => write!(
                f,
                "admitted input {} is not pending: unknown or already delivered",
                sequence.0
            ),
            Self::ContextNotOpen { sequence } => write!(
                f,
                "live context {} is not open: unknown or already completed",
                sequence.0
            ),
            Self::UnexpectedSchema { path } => write!(
                f,
                "open {}: session database schema does not match this build",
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
