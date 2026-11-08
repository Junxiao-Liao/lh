use std::{error::Error, fmt};

use rust_i18n::t;

use super::{
    sequence::ContextSeq,
    strings::{CONTEXT_NOT_OPEN, UNKNOWN_ENTRY},
};
use crate::{
    session::entry_tree::{EntryOrdinal, EntryTreeError},
    store::DatabaseError,
};

#[derive(Debug)]
pub enum LiveContextError {
    Database(DatabaseError),
    EntryTree(EntryTreeError),
    UnknownEntry { ordinal: EntryOrdinal },
    ContextNotOpen { sequence: ContextSeq },
}

impl From<DatabaseError> for LiveContextError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl fmt::Display for LiveContextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(source) => write!(f, "{source}"),
            Self::EntryTree(source) => write!(f, "{source}"),
            Self::UnknownEntry { ordinal } => {
                write!(f, "{}", t!(UNKNOWN_ENTRY, ordinal = ordinal.0))
            }
            Self::ContextNotOpen { sequence } => {
                write!(f, "{}", t!(CONTEXT_NOT_OPEN, sequence = sequence.0))
            }
        }
    }
}

impl Error for LiveContextError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
            Self::EntryTree(source) => Some(source),
            _ => None,
        }
    }
}
