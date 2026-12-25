use crate::{entry_tree::EntryOrdinal, provider::Usage, session_plan::PlanEntry, store::SessionId};

use super::{
    child::ChildSummary, deep_research::DeepResearchSummary,
    dynamic_workflow::DynamicWorkflowSummary, request_kind::RequestKind, task::TaskState,
    task::TaskSummary, tool_outcome::ToolOutcome, tool_role::ToolRole,
};

#[derive(Clone, Debug, PartialEq)]
pub enum SessionEvent {
    TurnStarted,
    InputsDelivered {
        texts: Vec<String>,
    },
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
    AssistantAnswerRestarted,
    AssistantTextDelta {
        delta: String,
    },
    AssistantThinkingDelta {
        delta: String,
    },
    ToolCallDelta {
        index: usize,
        call_id: Option<String>,
        tool_name: Option<String>,
        arguments_delta: String,
    },
    AssistantMessage {
        ordinal: EntryOrdinal,
        text: String,
    },
    ToolCallStarted {
        ordinal: EntryOrdinal,
        call_id: String,
        tool_name: String,
        role: ToolRole,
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
    SystemNotice {
        message: String,
    },
    Diagnostic {
        source: String,
        message: String,
    },
    BackgroundTaskStarted {
        task: TaskSummary,
    },
    BackgroundTaskUpdated {
        task: TaskSummary,
    },
    BackgroundTaskCompleted {
        task: TaskSummary,
        notification: String,
    },
    BackgroundTaskStalled {
        task: TaskSummary,
        notification: String,
    },
    ChildStarted {
        child: ChildSummary,
    },
    ChildUpdated {
        child: ChildSummary,
    },
    ChildCompleted {
        child: ChildSummary,
        notification: String,
    },
    SubtaskReportStored {
        ordinal: EntryOrdinal,
        child_id: SessionId,
        agent: String,
        status: TaskState,
        report: String,
    },
    DynamicWorkflowStarted {
        dynamic_workflow: DynamicWorkflowSummary,
    },
    DynamicWorkflowUpdated {
        dynamic_workflow: DynamicWorkflowSummary,
    },
    DynamicWorkflowCompleted {
        dynamic_workflow: DynamicWorkflowSummary,
        notification: String,
    },
    DeepResearchStarted {
        deep_research: DeepResearchSummary,
    },
    DeepResearchUpdated {
        deep_research: DeepResearchSummary,
    },
    DeepResearchCompleted {
        deep_research: DeepResearchSummary,
        notification: String,
    },
}
