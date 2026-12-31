use std::error::Error;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use rust_i18n::t;

use super::strings::{
    CREATE_DIRECTORY, DELETE_SAVED_MEMORY, IMPORT_PROJECT_STATE, INSPECT_PATH, LOCK_UPGRADE,
    MOVE_USER_STATE, NOT_A_DIRECTORY, RESOLVE_START,
};

#[derive(Debug)]
pub enum StateError {
    ResolveStart {
        path: PathBuf,
        source: io::Error,
    },
    InspectPath {
        path: PathBuf,
        source: io::Error,
    },
    CreateDirectory {
        path: PathBuf,
        source: io::Error,
    },
    NotADirectory {
        path: PathBuf,
    },
    LockUpgrade {
        path: PathBuf,
        source: io::Error,
    },
    MoveUserState {
        from: PathBuf,
        to: PathBuf,
        source: io::Error,
    },
    ImportProjectState {
        from: PathBuf,
        to: PathBuf,
        source: io::Error,
    },
    DeleteSavedMemory {
        path: PathBuf,
        source: io::Error,
    },
}

pub(super) fn path_exists(path: &Path) -> Result<bool, StateError> {
    path.try_exists().map_err(|source| StateError::InspectPath {
        path: path.to_path_buf(),
        source,
    })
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
            Self::NotADirectory { path } => {
                write!(f, "{}", t!(NOT_A_DIRECTORY, path = path.display()))
            }
            Self::LockUpgrade { path, source } => write!(
                f,
                "{}",
                t!(LOCK_UPGRADE, path = path.display(), source = source)
            ),
            Self::MoveUserState { from, to, source } => write!(
                f,
                "{}",
                t!(
                    MOVE_USER_STATE,
                    from = from.display(),
                    to = to.display(),
                    source = source
                )
            ),
            Self::ImportProjectState { from, to, source } => write!(
                f,
                "{}",
                t!(
                    IMPORT_PROJECT_STATE,
                    from = from.display(),
                    to = to.display(),
                    source = source
                )
            ),
            Self::DeleteSavedMemory { path, source } => write!(
                f,
                "{}",
                t!(DELETE_SAVED_MEMORY, path = path.display(), source = source)
            ),
        }
    }
}

impl Error for StateError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ResolveStart { source, .. }
            | Self::InspectPath { source, .. }
            | Self::CreateDirectory { source, .. }
            | Self::LockUpgrade { source, .. }
            | Self::MoveUserState { source, .. }
            | Self::ImportProjectState { source, .. }
            | Self::DeleteSavedMemory { source, .. } => Some(source),
            Self::NotADirectory { .. } => None,
        }
    }
}
