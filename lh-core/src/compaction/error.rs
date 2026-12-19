use std::{error::Error, fmt};

use rust_i18n::t;

use super::{
    checkpoint::CheckpointFailure,
    strings::{
        CHECKPOINT_EMPTY_SUMMARY, CHECKPOINT_LEAF_CHANGED, CHECKPOINT_NOT_SMALLER,
        CHECKPOINT_UNBALANCED, PAYLOAD_ENCODE,
    },
};
use crate::{entry_tree::EntryTreeError, provider::ProviderError};

#[derive(Debug)]
pub enum CompactionError {
    Provider(ProviderError),
    EntryTree(EntryTreeError),
    PayloadEncode { source: serde_json::Error },
    Checkpoint(CheckpointFailure),
}

impl From<ProviderError> for CompactionError {
    fn from(source: ProviderError) -> Self {
        Self::Provider(source)
    }
}

impl From<EntryTreeError> for CompactionError {
    fn from(source: EntryTreeError) -> Self {
        Self::EntryTree(source)
    }
}

impl fmt::Display for CompactionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Provider(source) => write!(f, "{source}"),
            Self::EntryTree(source) => write!(f, "{source}"),
            Self::PayloadEncode { source } => {
                write!(f, "{}", t!(PAYLOAD_ENCODE, source = source))
            }
            Self::Checkpoint(failure) => {
                let key = match failure {
                    CheckpointFailure::LeafChanged => CHECKPOINT_LEAF_CHANGED,
                    CheckpointFailure::EmptySummary => CHECKPOINT_EMPTY_SUMMARY,
                    CheckpointFailure::SummaryNotSmaller => CHECKPOINT_NOT_SMALLER,
                    CheckpointFailure::UnbalancedPairs => CHECKPOINT_UNBALANCED,
                };
                write!(f, "{}", t!(key))
            }
        }
    }
}

impl Error for CompactionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Provider(source) => Some(source),
            Self::EntryTree(source) => Some(source),
            Self::PayloadEncode { source } => Some(source),
            Self::Checkpoint(_) => None,
        }
    }
}
