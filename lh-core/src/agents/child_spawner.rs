//! The child-run capability the subagent and workflow tools receive: spawn or
//! continue a child, detach a foreground run, list active runs. The registry
//! in the session layer implements it; the tools never reach the turn loop.

use async_trait::async_trait;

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
    /// The resolved delegation backend (`"lh"` or a configured external entry name).
    pub backend: String,
    pub agent: String,
    pub task: String,
    pub label: String,
    /// The resolved, approved model the child runs; an external harness
    /// child carries none because the harness owns its model.
    pub model: Option<ModelReference>,
    pub background: bool,
    /// Whether a natural background end admits its notification to the
    /// parent; workflow children report to their script, not the parent.
    pub notify_parent: bool,
    /// Continue an idle child of the calling session; a running child rejects
    /// a second task and a different agent starts a new child.
    pub child_id: Option<SessionId>,
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
}

#[derive(Clone, Debug)]
pub struct ChildRunResult {
    pub summary: ChildSummary,
    pub status: TaskState,
    /// The bounded final report; an oversized report spools to the child
    /// output directory and the reference travels here.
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

/// The completion signal of a running child: resolves with its run result
/// when the child ends, or `None` if the registry dropped it unreconciled.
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
                "child {} is still running; a running child rejects a second task",
                child_id.as_str()
            ),
            Self::NotAChild { child_id } => write!(
                formatter,
                "session {} is not a child of this session",
                child_id.as_str()
            ),
            Self::Failed { reason } => write!(formatter, "{reason}"),
        }
    }
}

impl std::error::Error for ChildSpawnError {}

#[async_trait]
pub trait ChildSpawner: Send + Sync {
    /// Foreground: resolves when the child's report is stored (or the run is
    /// detached). Background: resolves immediately with the running summary.
    async fn spawn(&self, request: ChildSpawnRequest) -> Result<ChildSpawnOutcome, ChildSpawnError>;

    /// Moves the running foreground child to the background path without
    /// restarting it; returns false when no foreground child runs.
    fn detach_foreground(&self) -> bool;

    /// Active child runs, for the footer on open.
    async fn active(&self) -> Vec<ChildSummary>;

    /// Cancels one running child of this session; returns whether it was
    /// live. A workflow cancels its own children when its run stops.
    fn interrupt_child(&self, child_id: &SessionId) -> bool;

    /// Reads a recorded child of this session so continuation preserves the
    /// child's original backend and agent.
    async fn child_record(&self, child_id: &SessionId) -> Option<ChildRunRecord>;
}