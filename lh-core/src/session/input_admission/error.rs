use std::{error::Error, fmt};

use rust_i18n::t;

use super::{
    strings::{INPUT_NOT_PENDING, UNKNOWN_ENTRY},
    types::AdmissionSeq,
};
use crate::{
    session::entry_tree::{EntryOrdinal, EntryTreeError},
    store::DatabaseError,
};

#[derive(Debug)]
pub enum InputAdmissionError {
    Database(DatabaseError),
    EntryTree(EntryTreeError),
    UnknownEntry { ordinal: EntryOrdinal },
    InputNotPending { sequence: AdmissionSeq },
}

impl From<DatabaseError> for InputAdmissionError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl From<EntryTreeError> for InputAdmissionError {
    fn from(source: EntryTreeError) -> Self {
        Self::EntryTree(source)
    }
}

impl fmt::Display for InputAdmissionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(source) => write!(f, "{source}"),
            Self::EntryTree(source) => write!(f, "{source}"),
            Self::UnknownEntry { ordinal } => {
                write!(f, "{}", t!(UNKNOWN_ENTRY, ordinal = ordinal.0))
            }
            Self::InputNotPending { sequence } => {
                write!(f, "{}", t!(INPUT_NOT_PENDING, sequence = sequence.0))
            }
        }
    }
}

impl Error for InputAdmissionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
            Self::EntryTree(source) => Some(source),
            _ => None,
        }
    }
}
