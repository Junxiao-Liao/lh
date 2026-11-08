use std::{error::Error, fmt, path::PathBuf};

use rust_i18n::t;

use super::strings::{DATABASE, INVALID_ID, INVALID_PAYLOAD};

#[derive(Debug)]
pub enum DatabaseError {
    InvalidId(String),
    InvalidPayload,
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
            Self::Database { source, .. } => Some(source),
            _ => None,
        }
    }
}
