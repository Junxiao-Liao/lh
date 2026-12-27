use std::{collections::HashSet, error::Error, fmt, io, path::PathBuf};

use rust_i18n::t;

use super::strings::{
    CREATE_DIRECTORY, DATABASE, INVALID_ID, INVALID_PAYLOAD, LOCK, OLDER_VERSION_IS_RUNNING,
    UNSUPPORTED_SCHEMA_VERSION,
};

const IN_USE: [&str; 2] = ["database is locked", "database table is locked"];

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
    OlderVersionIsRunning {
        path: PathBuf,
    },
}

impl DatabaseError {
    pub(crate) fn may_pass(&self) -> bool {
        match self {
            Self::Lock { source, .. } => source.kind() == io::ErrorKind::TimedOut,
            Self::Database { source, .. } => is_busy(source),
            Self::OlderVersionIsRunning { .. } => true,
            Self::InvalidId(_)
            | Self::InvalidPayload
            | Self::CreateDirectory { .. }
            | Self::UnsupportedSchemaVersion { .. } => false,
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
                    source = without_repeated_causes(&source.to_string())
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
            Self::OlderVersionIsRunning { path } => {
                write!(f, "{}", t!(OLDER_VERSION_IS_RUNNING, path = path.display()))
            }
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

fn without_repeated_causes(message: &str) -> String {
    let mut seen = HashSet::new();
    message
        .split(": ")
        .filter(|cause| seen.insert(*cause))
        .collect::<Vec<_>>()
        .join(": ")
}

pub(super) fn is_busy(error: &toasty::Error) -> bool {
    let message = error.to_string();
    IN_USE.iter().any(|cause| message.contains(cause))
}
