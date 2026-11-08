use std::{error::Error, fmt, path::PathBuf};

use rust_i18n::t;

use super::strings::{INVALID_TITLE, SESSION_MISMATCH, UNEXPECTED_SCHEMA};
use crate::store::DatabaseError;

#[derive(Debug)]
pub enum SessionError {
    Database(DatabaseError),
    InvalidTitle,
    UnexpectedSchema {
        path: PathBuf,
    },
    SessionMismatch {
        path: PathBuf,
        expected: String,
        found: String,
    },
}

impl From<DatabaseError> for SessionError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(source) => write!(f, "{source}"),
            Self::InvalidTitle => write!(f, "{}", t!(INVALID_TITLE)),
            Self::UnexpectedSchema { path } => {
                write!(f, "{}", t!(UNEXPECTED_SCHEMA, path = path.display()))
            }
            Self::SessionMismatch {
                path,
                expected,
                found,
            } => write!(
                f,
                "{}",
                t!(
                    SESSION_MISMATCH,
                    path = path.display(),
                    expected = format!("{expected:?}"),
                    found = format!("{found:?}")
                )
            ),
        }
    }
}

impl Error for SessionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
            _ => None,
        }
    }
}
