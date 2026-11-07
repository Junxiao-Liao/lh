use std::{error::Error, fmt, path::PathBuf};

use rust_i18n::t;

use super::{
    EntryOrdinal,
    input_queue::AdmissionSeq,
    live_contexts::ContextSeq,
    strings::{
        CONTEXT_NOT_OPEN, DATABASE, INPUT_NOT_PENDING, INVALID_ID, INVALID_OUTPUT_PATH,
        INVALID_PAYLOAD, INVALID_TITLE, SESSION_MISMATCH, UNEXPECTED_SCHEMA, UNKNOWN_ENTRY,
    },
};

#[derive(Debug)]
pub enum StoreError {
    InvalidId(String),
    InvalidOutputPath(String),
    InvalidTitle,
    InvalidPayload,
    UnknownEntry {
        ordinal: EntryOrdinal,
    },
    InputNotPending {
        sequence: AdmissionSeq,
    },
    ContextNotOpen {
        sequence: ContextSeq,
    },
    UnexpectedSchema {
        path: PathBuf,
    },
    SessionMismatch {
        path: PathBuf,
        expected: String,
        found: String,
    },
    Database {
        path: PathBuf,
        operation: String,
        source: toasty::Error,
    },
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId(id) => {
                write!(f, "{}", t!(INVALID_ID, id = format!("{id:?}")))
            }
            Self::InvalidOutputPath(path) => {
                write!(f, "{}", t!(INVALID_OUTPUT_PATH, path = format!("{path:?}")))
            }
            Self::InvalidTitle => write!(f, "{}", t!(INVALID_TITLE)),
            Self::InvalidPayload => write!(f, "{}", t!(INVALID_PAYLOAD)),
            Self::UnknownEntry { ordinal } => {
                write!(f, "{}", t!(UNKNOWN_ENTRY, ordinal = ordinal.0))
            }
            Self::InputNotPending { sequence } => {
                write!(f, "{}", t!(INPUT_NOT_PENDING, sequence = sequence.0))
            }
            Self::ContextNotOpen { sequence } => {
                write!(f, "{}", t!(CONTEXT_NOT_OPEN, sequence = sequence.0))
            }
            Self::UnexpectedSchema { path } => {
                write!(f, "{}", t!(UNEXPECTED_SCHEMA, path = path.display()))
            }
            Self::SessionMismatch {
                path,
                expected,
                found,
            } => write!(
                f,
                "{}",
                t!(
                    SESSION_MISMATCH,
                    path = path.display(),
                    expected = format!("{expected:?}"),
                    found = format!("{found:?}")
                )
            ),
            Self::Database {
                path,
                operation,
                source,
            } => write!(
                f,
                "{}",
                t!(
                    DATABASE,
                    operation = operation.as_str(),
                    path = path.display(),
                    source = source
                )
            ),
        }
    }
}

impl Error for StoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database { source, .. } => Some(source),
            _ => None,
        }
    }
}
