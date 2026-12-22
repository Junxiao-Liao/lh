use async_trait::async_trait;
use rust_i18n::t;
use tokio_util::sync::CancellationToken;

use crate::{
    entry_tree::EntryOrdinal,
    provider::{ModelReference, Usage},
    session_events::{ChildSummary, TaskState},
    store::{SessionId, TimestampMs},
    tools::OutputFileReference,
};

use super::store::ChildRunRecord;

#[derive(Clone)]
pub struct ChildSpawnRequest {
    pub agent: String,
    pub task: String,
    pub label: String,
    pub model: ModelReference,
    pub effort: Option<f64>,
    pub background: bool,
    pub notify_parent: bool,
    pub child_id: Option<SessionId>,
    pub new_child_id: Option<SessionId>,
    pub cancel: CancellationToken,
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
}

#[derive(Clone, Debug)]
pub struct ChildRunResult {
    pub summary: ChildSummary,
    pub status: TaskState,
    pub report: String,
    pub usage: Option<Usage>,
    pub output_file: Option<OutputFileReference>,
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
            if let Some(result) = self.0.borrow_and_update().clone() {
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
    Running { child_id: SessionId },
    NotAChild { child_id: SessionId },
    Failed { reason: String },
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

    fn interrupt_child(&self, child_id: &SessionId) -> bool;

    async fn child_record(&self, child_id: &SessionId) -> Option<ChildRunRecord>;
}
