use std::{error::Error, fmt, io, path::PathBuf};

use rust_i18n::t;

use super::strings::{
    CREATE_DIRECTORY, DATABASE, INVALID_ID, INVALID_PAYLOAD, LOCK, UNSUPPORTED_SCHEMA_VERSION,
};

#[derive(Debug)]
pub enum DatabaseError {
    InvalidId(String),
    InvalidPayload,
    CreateDirectory {
        path: PathBuf,
        source: io::Error,
    },
    Lock {
        path: PathBuf,
        source: io::Error,
    },
    Database {
        path: PathBuf,
        operation: String,
        source: toasty::Error,
    },
    UnsupportedSchemaVersion {
        path: PathBuf,
        found: i64,
        supported: i64,
    },
}

impl DatabaseError {
    pub(crate) fn lease_timeout(path: &std::path::Path, operation: &str) -> Self {
        Self::Lock {
            path: path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("timed out waiting for database generation during {operation}"),
            ),
        }
    }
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
            Self::Lock { path, source } => {
                write!(f, "{}", t!(LOCK, path = path.display(), source = source))
            }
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
            Self::UnsupportedSchemaVersion {
                path,
                found,
                supported,
            } => write!(
                f,
                "{}",
                t!(
                    UNSUPPORTED_SCHEMA_VERSION,
                    path = path.display(),
                    found = found,
                    supported = supported
                )
            ),
        }
    }
}

impl Error for DatabaseError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::CreateDirectory { source, .. } | Self::Lock { source, .. } => Some(source),
            Self::Database { source, .. } => Some(source),
            _ => None,
        }
    }
}
