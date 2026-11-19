use crate::{entry_tree::EntryOrdinal, provider::Usage, session_plan::PlanEntry};

use super::request_kind::RequestKind;

/// The live-view outcome of a tool call. It mirrors the storage vocabulary in
/// `tools` without importing it: the event feature sits below tools, so the
/// turn loop maps the stored result onto this view when it emits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolOutcome {
    Completed,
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
}