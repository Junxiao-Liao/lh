use std::{error::Error, fmt};

use crate::{entry_tree::EntryTreeError, store::DatabaseError};

#[derive(Debug)]
pub enum InputAdmissionError {
    Database(DatabaseError),
    EntryTree(EntryTreeError),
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
        }
    }
}

impl Error for InputAdmissionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
            Self::EntryTree(source) => Some(source),
        }
    }
}
