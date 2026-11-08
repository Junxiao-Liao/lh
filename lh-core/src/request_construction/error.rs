use std::{error::Error, fmt};

use rust_i18n::t;

use super::strings::INVALID_TRANSCRIPT;
use crate::session::entry_tree::{EntryOrdinal, EntryTreeError};

#[derive(Debug)]
pub enum RequestConstructionError {
    EntryTree(EntryTreeError),
    InvalidTranscript { ordinal: EntryOrdinal },
}

impl From<EntryTreeError> for RequestConstructionError {
    fn from(source: EntryTreeError) -> Self {
        Self::EntryTree(source)
    }
}

impl fmt::Display for RequestConstructionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EntryTree(source) => write!(f, "{source}"),
            Self::InvalidTranscript { ordinal } => {
                write!(f, "{}", t!(INVALID_TRANSCRIPT, ordinal = ordinal.0))
            }
        }
    }
}

impl Error for RequestConstructionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::EntryTree(source) => Some(source),
            Self::InvalidTranscript { .. } => None,
        }
    }
}
