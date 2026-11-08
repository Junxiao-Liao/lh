use std::{error::Error, fmt, path::PathBuf};

use rust_i18n::t;

use super::strings::{PROJECT_GRANT_UNAVAILABLE, UNKNOWN_ENTRY};
use crate::{
    session::entry_tree::{EntryOrdinal, EntryTreeError},
    store::DatabaseError,
};

#[derive(Debug)]
pub enum ApprovalError {
    Database(DatabaseError),
    EntryTree(EntryTreeError),
    UnknownEntry { ordinal: EntryOrdinal },
}

impl From<DatabaseError> for ApprovalError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl fmt::Display for ApprovalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(source) => write!(f, "{source}"),
            Self::EntryTree(source) => write!(f, "{source}"),
            Self::UnknownEntry { ordinal } => {
                write!(f, "{}", t!(UNKNOWN_ENTRY, ordinal = ordinal.0))
            }
        }
    }
}

impl Error for ApprovalError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
            Self::EntryTree(source) => Some(source),
            Self::UnknownEntry { .. } => None,
        }
    }
}

#[derive(Debug)]
pub enum ProjectGrantError {
    Database(DatabaseError),
    Unavailable { path: PathBuf },
}

impl fmt::Display for ProjectGrantError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(source) => write!(f, "{source}"),
            Self::Unavailable { path } => {
                write!(
                    f,
                    "{}",
                    t!(PROJECT_GRANT_UNAVAILABLE, path = path.display())
                )
            }
        }
    }
}

impl Error for ProjectGrantError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
            Self::Unavailable { .. } => None,
        }
    }
}
