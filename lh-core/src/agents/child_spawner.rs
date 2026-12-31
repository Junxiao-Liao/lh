use async_trait::async_trait;
use rust_i18n::t;
use serde::Serialize;
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

use crate::{
    entry_tree::EntryOrdinal,
    provider::{ModelReference, Usage},
    session_events::{ChildDisposition, ChildSummary, TaskState},
    store::{SessionId, TimestampMs},
    tools::OutputFileReference,
};

use super::store::ChildRunRecord;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildCancelScope {
    CallerTurn,
    SessionLifetime,
}

#[derive(Clone)]
pub struct ChildSpawnRequest {
    pub agent: String,
    pub task: String,
    pub label: String,
    pub model: ModelReference,
    pub effort: Option<f64>,
    pub background: bool,
    pub notify_parent: bool,
    pub cancel_scope: ChildCancelScope,
    pub resuming: bool,
    pub child_id: Option<SessionId>,
    pub new_child_id: Option<SessionId>,
    pub cancel: CancellationToken,
    pub response_usages: Option<UnboundedSender<Usage>>,
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
}

#[derive(Clone, Debug)]
pub struct ChildRunResult {
    pub summary: ChildSummary,
    pub status: TaskState,
    pub report: String,
    pub full_report: String,
    pub usage: Option<Usage>,
    pub output_file: Option<OutputFileReference>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChildToolCallSnapshot {
    pub call_id: String,
    pub tool_name: String,
    pub outcome: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChildInspection {
    pub child_id: SessionId,
    pub agent: String,
    pub label: String,
    pub disposition: ChildDisposition,
    pub state: TaskState,
    pub model: String,
    pub attempt: u32,
    pub resumable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
    pub created_at_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent_tool_calls: Vec<ChildToolCallSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_spool_path: Option<String>,
    #[serde(skip)]
    pub last_output: Option<String>,
}

#[derive(Debug)]
pub enum ChildSpawnOutcome {
    Completed(ChildRunResult),
    Running {
        summary: ChildSummary,
        completion: ChildCompletion,
    },
}

#[derive(Debug)]
pub struct ChildCompletion(tokio::sync::watch::Receiver<Option<ChildRunResult>>);

impl ChildCompletion {
    pub(crate) fn new(receiver: tokio::sync::watch::Receiver<Option<ChildRunResult>>) -> Self {
        Self(receiver)
    }

    pub async fn wait(mut self) -> Option<ChildRunResult> {
        loop {
            let current = self.0.borrow_and_update().clone();
            if let Some(result) = current {
                return Some(result);
            }
            if self.0.changed().await.is_err() {
                return None;
            }
        }
    }
}

#[derive(Debug)]
pub enum ChildSpawnError {
    Running {
        child_id: SessionId,
    },
    NotAChild {
        child_id: SessionId,
    },
    AgentMismatch {
        child_id: SessionId,
        requested: String,
        actual: String,
    },
    LegacyBackend {
        child_id: SessionId,
    },
    NotResumable {
        child_id: SessionId,
        state: TaskState,
    },
    Failed {
        reason: String,
    },
}

impl std::fmt::Display for ChildSpawnError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Running { child_id } => write!(
                formatter,
                "{}",
                t!(
                    super::strings::CHILD_STILL_RUNNING,
                    child_id = child_id.as_str()
                )
            ),
            Self::NotAChild { child_id } => write!(
                formatter,
                "{}",
                t!(super::strings::NOT_A_CHILD, child_id = child_id.as_str())
            ),
            Self::AgentMismatch {
                child_id,
                requested,
                actual,
            } => write!(
                formatter,
                "{}",
                t!(
                    super::strings::AGENT_MISMATCH,
                    child_id = child_id.as_str(),
                    requested = requested.as_str(),
                    actual = actual.as_str()
                )
            ),
            Self::LegacyBackend { child_id } => write!(
                formatter,
                "{}",
                t!(
                    super::strings::LEGACY_EXTERNAL_CHILD_REMOVED,
                    child_id = child_id.as_str()
                )
            ),
            Self::NotResumable { child_id, state } => write!(
                formatter,
                "{}",
                t!(
                    super::strings::NOT_RESUMABLE,
                    child_id = child_id.as_str(),
                    state = state.as_str()
                )
            ),
            Self::Failed { reason } => write!(formatter, "{reason}"),
        }
    }
}

impl std::error::Error for ChildSpawnError {}

#[async_trait]
pub trait ChildSpawner: Send + Sync {
    async fn spawn(&self, request: ChildSpawnRequest)
    -> Result<ChildSpawnOutcome, ChildSpawnError>;

    fn detach_foreground(&self) -> bool;

    async fn active(&self) -> Vec<ChildSummary>;

    async fn all_children(&self) -> Vec<ChildRunRecord>;

    fn interrupt_child(&self, child_id: &SessionId) -> bool;

    async fn cancel_child(
        &self,
        child_id: &SessionId,
        now: TimestampMs,
    ) -> Result<ChildRunRecord, ChildSpawnError>;

    async fn inspect_child(&self, child_id: &SessionId)
    -> Result<ChildInspection, ChildSpawnError>;

    async fn recorded_usage(&self, child_id: &SessionId) -> Option<Usage>;

    async fn child_record(&self, child_id: &SessionId) -> Option<ChildRunRecord>;
}
