use std::fmt;

use rust_i18n::t;

use super::strings::{
    DISCOVERY_READ, FANOUT_DENIED, INTERRUPTED, INVALID_ARGUMENTS, INVALID_ORIGIN, INVALID_STATE,
    RUN_NOT_FOUND, SCRIPT_FAILED, SPAWN_FAILED, TRUST_FAILED, TRUST_REQUIRED,
};
use crate::store::DatabaseError;

#[derive(Debug)]
pub enum DynamicWorkflowsError {
    Database(DatabaseError),
    InvalidState { value: String },
    InvalidOrigin { value: String },
    Script { detail: String },
    Spawn { detail: String },
    FanoutDenied { reason: String },
    Interrupted,
    TrustRequired { name: String },
    Trust { detail: String },
    Discovery { name: String, detail: String },
    InvalidArguments { detail: String },
    RunNotFound { run_id: String },
}

impl From<DatabaseError> for DynamicWorkflowsError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl fmt::Display for DynamicWorkflowsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Database(source) => source.to_string(),
            Self::InvalidState { value } => t!(INVALID_STATE, value = value.as_str()).to_string(),
            Self::InvalidOrigin { value } => t!(INVALID_ORIGIN, value = value.as_str()).to_string(),
            Self::Script { detail } => t!(SCRIPT_FAILED, detail = detail.as_str()).to_string(),
            Self::Spawn { detail } => t!(SPAWN_FAILED, detail = detail.as_str()).to_string(),
            Self::FanoutDenied { reason } => {
                t!(FANOUT_DENIED, reason = reason.as_str()).to_string()
            }
            Self::Interrupted => t!(INTERRUPTED).to_string(),
            Self::TrustRequired { name } => t!(TRUST_REQUIRED, name = name.as_str()).to_string(),
            Self::Trust { detail } => t!(TRUST_FAILED, detail = detail.as_str()).to_string(),
            Self::Discovery { name, detail } => t!(
                DISCOVERY_READ,
                name = name.as_str(),
                detail = detail.as_str()
            )
            .to_string(),
            Self::InvalidArguments { detail } => {
                t!(INVALID_ARGUMENTS, detail = detail.as_str()).to_string()
            }
            Self::RunNotFound { run_id } => t!(RUN_NOT_FOUND, run_id = run_id.as_str()).to_string(),
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for DynamicWorkflowsError {}
