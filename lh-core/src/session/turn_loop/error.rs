use std::{error::Error, fmt, path::PathBuf};

use rust_i18n::t;

use super::{
    context::LiveContextError,
    strings::{
        BUSY, EMPTY_INPUT, INTERRUPTED, PAYLOAD_ENCODE, SESSION_LOCK_IO,
        SESSION_LOCKED_BY_ANOTHER_PROCESS,
    },
};
use crate::{
    agents::AgentsError, compaction::CompactionError, deep_research::DeepResearchError,
    dynamic_workflows::DynamicWorkflowsError, entry_tree::EntryTreeError,
    input_admission::InputAdmissionError, provider::ProviderError,
    request_construction::RequestConstructionError, session::SessionError,
    session_plan::SessionPlanError, tools::tasks::BackgroundTaskError,
};

#[derive(Debug)]
pub enum TurnLoopError {
    Session(SessionError),
    EntryTree(EntryTreeError),
    InputAdmission(InputAdmissionError),
    LiveContext(LiveContextError),
    RequestConstruction(RequestConstructionError),
    SessionPlan(SessionPlanError),
    Provider(ProviderError),
    Compaction(CompactionError),
    BackgroundTask(BackgroundTaskError),
    Agents(AgentsError),
    DynamicWorkflows(DynamicWorkflowsError),
    DeepResearch(DeepResearchError),
    DelegationUnavailable,
    Busy {
        lock_file: PathBuf,
    },
    SessionLockedByAnotherProcess {
        lock_file: PathBuf,
    },
    SessionLockIo {
        lock_file: PathBuf,
        source: std::io::Error,
    },
    EmptyInput,
    Interrupted,
    PayloadEncode {
        source: serde_json::Error,
    },
}

impl From<SessionError> for TurnLoopError {
    fn from(source: SessionError) -> Self {
        Self::Session(source)
    }
}

impl fmt::Display for TurnLoopError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Session(source) => write!(f, "{source}"),
            Self::EntryTree(source) => write!(f, "{source}"),
            Self::InputAdmission(source) => write!(f, "{source}"),
            Self::LiveContext(source) => write!(f, "{source}"),
            Self::RequestConstruction(source) => write!(f, "{source}"),
            Self::SessionPlan(source) => write!(f, "{source}"),
            Self::Provider(source) => write!(f, "{source}"),
            Self::Compaction(source) => write!(f, "{source}"),
            Self::BackgroundTask(source) => write!(f, "{source}"),
            Self::Agents(source) => write!(f, "{source}"),
            Self::DynamicWorkflows(source) => write!(f, "{source}"),
            Self::DeepResearch(source) => write!(f, "{source}"),
            Self::DelegationUnavailable => {
                write!(f, "{}", t!(crate::session::strings::DELEGATION_UNAVAILABLE))
            }
            Self::Busy { lock_file } => {
                write!(f, "{}", t!(BUSY, lock_file = lock_file.display()))
            }
            Self::SessionLockedByAnotherProcess { lock_file } => {
                write!(
                    f,
                    "{}",
                    t!(
                        SESSION_LOCKED_BY_ANOTHER_PROCESS,
                        lock_file = lock_file.display()
                    )
                )
            }
            Self::SessionLockIo { lock_file, source } => {
                write!(
                    f,
                    "{}",
                    t!(
                        SESSION_LOCK_IO,
                        lock_file = lock_file.display(),
                        source = source
                    )
                )
            }
            Self::EmptyInput => write!(f, "{}", t!(EMPTY_INPUT)),
            Self::Interrupted => write!(f, "{}", t!(INTERRUPTED)),
            Self::PayloadEncode { source } => {
                write!(f, "{}", t!(PAYLOAD_ENCODE, source = source))
            }
        }
    }
}

impl Error for TurnLoopError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Session(source) => Some(source),
            Self::EntryTree(source) => Some(source),
            Self::InputAdmission(source) => Some(source),
            Self::LiveContext(source) => Some(source),
            Self::RequestConstruction(source) => Some(source),
            Self::SessionPlan(source) => Some(source),
            Self::Provider(source) => Some(source),
            Self::Compaction(source) => Some(source),
            Self::BackgroundTask(source) => Some(source),
            Self::Agents(source) => Some(source),
            Self::DynamicWorkflows(source) => Some(source),
            Self::DeepResearch(source) => Some(source),
            Self::SessionLockIo { source, .. } => Some(source),
            Self::PayloadEncode { source } => Some(source),
            _ => None,
        }
    }
}
