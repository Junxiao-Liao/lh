use std::{fmt, path::PathBuf};

use rust_i18n::t;

use super::strings::{
    ALREADY_RUNNING, DISCOVERY_READ, INTERRUPTED, INVALID_ORIGIN, INVALID_STATE, NAME_TAKEN,
    RUN_NOT_FOUND, SAVE_FAILED, SCRIPT_FAILED, TRUST_FAILED, UNUSABLE_NAME,
};
use crate::store::DatabaseError;

#[derive(Debug)]
pub enum DynamicWorkflowsError {
    Database(DatabaseError),
    InvalidState { value: String },
    InvalidOrigin { value: String },
    Script { detail: String },
    Interrupted,
    Trust { detail: String },
    Discovery { name: String, detail: String },
    RunNotFound { run_id: String },
    AlreadyRunning { run_id: String },
    UnusableName { name: String },
    NameTaken { name: String },
    Save { path: PathBuf, detail: String },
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
            Self::Interrupted => t!(INTERRUPTED).to_string(),
            Self::Trust { detail } => t!(TRUST_FAILED, detail = detail.as_str()).to_string(),
            Self::Discovery { name, detail } => t!(
                DISCOVERY_READ,
                name = name.as_str(),
                detail = detail.as_str()
            )
            .to_string(),
            Self::AlreadyRunning { run_id } => {
                t!(ALREADY_RUNNING, run_id = run_id.as_str()).to_string()
            }
            Self::UnusableName { name } => t!(UNUSABLE_NAME, name = name.as_str()).to_string(),
            Self::NameTaken { name } => t!(NAME_TAKEN, name = name.as_str()).to_string(),
            Self::Save { path, detail } => t!(
                SAVE_FAILED,
                path = path.display().to_string(),
                detail = detail.as_str()
            )
            .to_string(),
            Self::RunNotFound { run_id } => t!(RUN_NOT_FOUND, run_id = run_id.as_str()).to_string(),
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for DynamicWorkflowsError {}
