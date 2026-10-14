use std::error::Error;
use std::fmt;
use std::io;
use std::path::PathBuf;

/// What resolving a workspace root or creating its state tree can fail with.
#[derive(Debug)]
pub enum StateError {
    ResolveStart { path: PathBuf, source: io::Error },
    InspectPath { path: PathBuf, source: io::Error },
    CreateDirectory { path: PathBuf, source: io::Error },
    WriteIgnoreFile { path: PathBuf, source: io::Error },
    NotADirectory { path: PathBuf },
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ResolveStart { path, source } => {
                write!(
                    f,
                    "resolve workspace start directory {}: {source}",
                    path.display()
                )
            }
            Self::InspectPath { path, source } => {
                write!(f, "inspect path {}: {source}", path.display())
            }
            Self::CreateDirectory { path, source } => {
                write!(f, "create directory {}: {source}", path.display())
            }
            Self::WriteIgnoreFile { path, source } => {
                write!(f, "write ignore file {}: {source}", path.display())
            }
            Self::NotADirectory { path } => write!(f, "expected a directory at {}", path.display()),
        }
    }
}

impl Error for StateError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ResolveStart { source, .. }
            | Self::InspectPath { source, .. }
            | Self::CreateDirectory { source, .. }
            | Self::WriteIgnoreFile { source, .. } => Some(source),
            Self::NotADirectory { .. } => None,
        }
    }
}
