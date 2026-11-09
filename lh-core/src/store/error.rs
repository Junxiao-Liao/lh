use std::{error::Error, fmt, io, path::PathBuf};

use rust_i18n::t;

use super::strings::{CREATE_DIRECTORY, DATABASE, INVALID_ID, INVALID_PAYLOAD};

#[derive(Debug)]
pub enum DatabaseError {
    InvalidId(String),
    InvalidPayload,
    CreateDirectory {
        path: PathBuf,
        source: io::Error,
    },
    Database {
        path: PathBuf,
        operation: String,
        source: toasty::Error,
    },
}

impl fmt::Display for DatabaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId(id) => write!(f, "{}", t!(INVALID_ID, id = format!("{id:?}"))),
            Self::InvalidPayload => write!(f, "{}", t!(INVALID_PAYLOAD)),
            Self::CreateDirectory { path, source } => write!(
                f,
                "{}",
                t!(CREATE_DIRECTORY, path = path.display(), source = source)
            ),
            Self::Database {
                path,
                operation,
                source,
            } => write!(
                f,
                "{}",
                t!(
                    DATABASE,
                    path = path.display(),
                    operation = operation.as_str(),
                    source = source
                )
            ),
        }
    }
}

impl Error for DatabaseError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::CreateDirectory { source, .. } => Some(source),
            Self::Database { source, .. } => Some(source),
            _ => None,
        }
    }
}
