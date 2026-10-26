use std::{error::Error, fmt, io, path::PathBuf};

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
            Self::Busy { path } => write!(
                f,
                "session writer lock {} is held by another owner",
                path.display()
            ),
            Self::Io {
                path,
                operation,
                source,
            } => write!(f, "{operation} at {}: {source}", path.display()),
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
