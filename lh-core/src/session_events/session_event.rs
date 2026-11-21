use crate::{entry_tree::EntryOrdinal, provider::Usage, session_plan::PlanEntry};

use super::{request_kind::RequestKind, task::TaskSummary};

/// The live-view outcome of a tool call. It mirrors the storage vocabulary in
/// `tools` without importing it: the event feature sits below tools, so the
/// turn loop maps the stored result onto this view when it emits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolOutcome {
    Completed,
    Running,
    Failed,
    Rejected,
    Interrupted,
    Unknown,
}

/// A live session event for the frontend. Payloads are plain data so the event
/// feature imports no capability feature; the durable record stays the entry
/// tree and the frontend reconciles from it on resume.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionEvent {
    TurnStarted,
    RequestCompleted {
        kind: RequestKind,
        usage: Option<Usage>,
        duration_ms: u64,
    },
    CompactionCompleted {
        ordinal: EntryOrdinal,
    },
    CompactionFailed {
        message: String,
    },
    AssistantMessage {
        ordinal: EntryOrdinal,
        text: String,
    },
    ToolCallStarted {
        ordinal: EntryOrdinal,
        call_id: String,
        tool_name: String,
        operation: String,
    },
    ToolProgress {
        call_id: String,
        output_tail: String,
    },
    ToolResultStored {
        ordinal: EntryOrdinal,
        call_id: String,
        tool_name: String,
        outcome: ToolOutcome,
        bounded_output: Option<String>,
        output_file: Option<String>,
        duration_ms: u64,
    },
    TurnBoundary {
        ordinal: EntryOrdinal,
    },
    PlanUpdated {
        entries: Vec<PlanEntry>,
    },
    MemoryRebuildFailed {
        message: String,
    },
    BackgroundTaskStarted {
        task: TaskSummary,
    },
    BackgroundTaskUpdated {
        task: TaskSummary,
    },
    /// A background task finished. `notification` is the message admitted to
    /// the session for natural ends; an interrupted task carries the notice
    /// text for display but admits nothing, so an interrupt never starts a
    /// turn by itself.
    BackgroundTaskCompleted {
        task: TaskSummary,
        notification: String,
    },
    BackgroundTaskStalled {
        task: TaskSummary,
        notification: String,
    },
}