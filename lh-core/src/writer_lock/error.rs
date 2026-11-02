use std::{error::Error, fmt, io, path::PathBuf};

use rust_i18n::t;

use super::strings::{BUSY, IO};

#[derive(Debug)]
pub enum LockError {
    Busy {
        path: PathBuf,
    },
    Io {
        path: PathBuf,
        operation: String,
        source: io::Error,
    },
}

impl fmt::Display for LockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy { path } => write!(f, "{}", t!(BUSY, path = path.display())),
            Self::Io {
                path,
                operation,
                source,
            } => write!(
                f,
                "{}",
                t!(
                    IO,
                    operation = operation.as_str(),
                    path = path.display(),
                    source = source
                )
            ),
        }
    }
}

impl Error for LockError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
