use std::{error::Error, fmt, path::PathBuf};

use rust_i18n::t;

use crate::{provider::ProviderError, store::DatabaseError};

use super::strings::{
    CONTRACT_MISMATCH, INTERRUPTED, INVALID_DEPTH, INVALID_GAP_STATUS, INVALID_PASSAGE_ID,
    INVALID_SOURCE_KIND, INVALID_SOURCE_STATUS, INVALID_STATE, INVALID_STEP_STATE,
    INVALID_STOP_REASON, INVALID_VERDICT, IO_FAILED, MODEL_RESOLUTION_FAILED,
    MODEL_RESPONSE_INVALID, PASSAGE_NOT_FOUND, PROVIDER_FAILED, RUN_IN_USE, RUN_NOT_FOUND,
};

#[derive(Debug)]
pub enum DeepResearchError {
    Database(DatabaseError),
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Provider(ProviderError),
    ModelResolution {
        detail: String,
    },
    ModelResponse {
        stage: String,
        detail: String,
    },
    ContractMismatch {
        tool_name: String,
        detail: String,
    },
    RunNotFound {
        run_id: String,
    },
    RunInUse {
        run_id: String,
    },
    PassageNotFound {
        run_id: String,
        passage_id: String,
    },
    InvalidPassageId {
        value: String,
    },
    InvalidState {
        value: String,
    },
    InvalidDepth {
        value: String,
    },
    InvalidStopReason {
        value: String,
    },
    InvalidGapStatus {
        value: String,
    },
    InvalidSourceKind {
        value: String,
    },
    InvalidSourceStatus {
        value: String,
    },
    InvalidStepState {
        value: String,
    },
    InvalidVerdict {
        value: String,
    },
    Interrupted,
}

impl From<DatabaseError> for DeepResearchError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl From<ProviderError> for DeepResearchError {
    fn from(source: ProviderError) -> Self {
        Self::Provider(source)
    }
}

impl fmt::Display for DeepResearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(source) => write!(f, "{source}"),
            Self::Io { path, source } => {
                write!(
                    f,
                    "{}",
                    t!(IO_FAILED, path = path.display(), detail = source)
                )
            }
            Self::Provider(source) => write!(f, "{}", t!(PROVIDER_FAILED, detail = source)),
            Self::ModelResolution { detail } => {
                write!(f, "{}", t!(MODEL_RESOLUTION_FAILED, detail = detail))
            }
            Self::ModelResponse { stage, detail } => {
                write!(
                    f,
                    "{}",
                    t!(MODEL_RESPONSE_INVALID, stage = stage, detail = detail)
                )
            }
            Self::ContractMismatch { tool_name, detail } => {
                write!(
                    f,
                    "{}",
                    t!(CONTRACT_MISMATCH, tool_name = tool_name, detail = detail)
                )
            }
            Self::RunNotFound { run_id } => {
                write!(f, "{}", t!(RUN_NOT_FOUND, run_id = run_id))
            }
            Self::RunInUse { run_id } => {
                write!(f, "{}", t!(RUN_IN_USE, run_id = run_id))
            }
            Self::PassageNotFound { run_id, passage_id } => {
                write!(
                    f,
                    "{}",
                    t!(PASSAGE_NOT_FOUND, run_id = run_id, passage_id = passage_id)
                )
            }
            Self::InvalidPassageId { value } => {
                write!(f, "{}", t!(INVALID_PASSAGE_ID, value = value))
            }
            Self::InvalidState { value } => write!(f, "{}", t!(INVALID_STATE, value = value)),
            Self::InvalidDepth { value } => write!(f, "{}", t!(INVALID_DEPTH, value = value)),
            Self::InvalidStopReason { value } => {
                write!(f, "{}", t!(INVALID_STOP_REASON, value = value))
            }
            Self::InvalidGapStatus { value } => {
                write!(f, "{}", t!(INVALID_GAP_STATUS, value = value))
            }
            Self::InvalidSourceKind { value } => {
                write!(f, "{}", t!(INVALID_SOURCE_KIND, value = value))
            }
            Self::InvalidSourceStatus { value } => {
                write!(f, "{}", t!(INVALID_SOURCE_STATUS, value = value))
            }
            Self::InvalidStepState { value } => {
                write!(f, "{}", t!(INVALID_STEP_STATE, value = value))
            }
            Self::InvalidVerdict { value } => write!(f, "{}", t!(INVALID_VERDICT, value = value)),
            Self::Interrupted => write!(f, "{}", t!(INTERRUPTED)),
        }
    }
}

impl Error for DeepResearchError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
            Self::Io { source, .. } => Some(source),
            Self::Provider(source) => Some(source),
            _ => None,
        }
    }
}
