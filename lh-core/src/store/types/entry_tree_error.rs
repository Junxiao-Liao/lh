use std::{error::Error, fmt};

use rust_i18n::t;

use crate::store::{
    DatabaseError,
    strings::{INVALID_TRANSCRIPT, PAYLOAD_ENCODE, UNKNOWN_ENTRY},
    types::entry_ordinal::EntryOrdinal,
};

#[derive(Debug)]
pub enum EntryTreeError {
    Database(DatabaseError),
    UnknownEntry { ordinal: EntryOrdinal },
    InvalidTranscript { ordinal: EntryOrdinal },
    PayloadEncode { source: serde_json::Error },
}

impl From<DatabaseError> for EntryTreeError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl fmt::Display for EntryTreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(source) => write!(f, "{source}"),
            Self::UnknownEntry { ordinal } => {
                write!(f, "{}", t!(UNKNOWN_ENTRY, ordinal = ordinal.0))
            }
            Self::InvalidTranscript { ordinal } => {
                write!(f, "{}", t!(INVALID_TRANSCRIPT, ordinal = ordinal.0))
            }
            Self::PayloadEncode { source } => {
                write!(f, "{}", t!(PAYLOAD_ENCODE, source = source))
            }
        }
    }
}

impl Error for EntryTreeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
            Self::PayloadEncode { source } => Some(source),
            _ => None,
        }
    }
}
