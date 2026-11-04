use std::{error::Error, fmt, path::PathBuf};

use rust_i18n::t;

use super::strings::{BUSY, EMPTY_INPUT, INTERRUPTED, INVALID_TRANSCRIPT, PAYLOAD_ENCODE};
use crate::{
    provider::ProviderError,
    session_store::{EntryOrdinal, StoreError},
    writer_lock::LockError,
};

#[derive(Debug)]
pub enum RunnerError {
    Busy { lock_file: PathBuf },
    Lock(LockError),
    EmptyInput,
    Store(StoreError),
    Provider(ProviderError),
    PayloadEncode { source: serde_json::Error },
    InvalidTranscript { ordinal: EntryOrdinal },
    Interrupted,
}

impl From<StoreError> for RunnerError {
    fn from(source: StoreError) -> Self {
        Self::Store(source)
    }
}

impl From<ProviderError> for RunnerError {
    fn from(source: ProviderError) -> Self {
        Self::Provider(source)
    }
}

impl fmt::Display for RunnerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy { lock_file } => {
                write!(f, "{}", t!(BUSY, lock_file = lock_file.display()))
            }
            Self::Lock(source) => write!(f, "{source}"),
            Self::EmptyInput => write!(f, "{}", t!(EMPTY_INPUT)),
            Self::Store(source) => write!(f, "{source}"),
            Self::Provider(source) => write!(f, "{source}"),
            Self::PayloadEncode { source } => {
                write!(f, "{}", t!(PAYLOAD_ENCODE, source = source))
            }
            Self::InvalidTranscript { ordinal } => {
                write!(f, "{}", t!(INVALID_TRANSCRIPT, ordinal = ordinal.0))
            }
            Self::Interrupted => write!(f, "{}", t!(INTERRUPTED)),
        }
    }
}

impl Error for RunnerError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Lock(source) => Some(source),
            Self::Store(source) => Some(source),
            Self::Provider(source) => Some(source),
            Self::PayloadEncode { source } => Some(source),
            _ => None,
        }
    }
}
