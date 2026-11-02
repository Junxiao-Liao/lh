use std::error::Error;
use std::fmt;
use std::io;
use std::path::PathBuf;

use rust_i18n::t;

use super::strings::{
    CREATE_DIRECTORY, INSPECT_PATH, NOT_A_DIRECTORY, RESOLVE_START, WRITE_IGNORE_FILE,
};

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
            Self::ResolveStart { path, source } => write!(
                f,
                "{}",
                t!(RESOLVE_START, path = path.display(), source = source)
            ),
            Self::InspectPath { path, source } => write!(
                f,
                "{}",
                t!(INSPECT_PATH, path = path.display(), source = source)
            ),
            Self::CreateDirectory { path, source } => write!(
                f,
                "{}",
                t!(CREATE_DIRECTORY, path = path.display(), source = source)
            ),
            Self::WriteIgnoreFile { path, source } => write!(
                f,
                "{}",
                t!(WRITE_IGNORE_FILE, path = path.display(), source = source)
            ),
            Self::NotADirectory { path } => {
                write!(f, "{}", t!(NOT_A_DIRECTORY, path = path.display()))
            }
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
