use crate::{
    agents::{SubtaskReport, payload_subtask_report},
    compaction::{CompactionSummaryPayload, decode_summary},
    entry_tree::{
        EntryKind, MessageEntry, PartialAssistantPayload, entry_text, payload_partial_assistant,
    },
    project_state::ProjectStatePaths,
    provider::{ReasoningBlock, ToolCall},
    tools::ToolResult,
};

#[derive(Clone, Debug)]
pub enum EntryPayload {
    UserMessage(String),
    AssistantMessage(String),
    AssistantReasoning(Vec<ReasoningBlock>),
    PartialAssistant(PartialAssistantPayload),
    ToolCall(ToolCall),
    ToolResult(Box<ToolResult>),
    TurnBoundary,
    CompactionSummary(CompactionSummaryPayload),
    SubtaskReport(SubtaskReport),
    Malformed { kind: EntryKind, raw: String },
}

impl EntryPayload {
    pub fn with_output_files_resolved_in(self, project: &ProjectStatePaths) -> Self {
        match self {
            Self::ToolResult(result) => {
                Self::ToolResult(Box::new(result.with_output_file_resolved_in(project)))
            }
            Self::SubtaskReport(report) => {
                Self::SubtaskReport(report.with_output_file_resolved_in(project))
            }
            other => other,
        }
    }
}

pub fn decode_entry(entry: &MessageEntry) -> EntryPayload {
    match entry.kind {
        EntryKind::UserMessage => {
            entry_text(entry).map_or_else(|_| malformed(entry), EntryPayload::UserMessage)
        }
        EntryKind::AssistantMessage => serde_json::from_str::<String>(&entry.payload)
            .map_or_else(|_| malformed(entry), EntryPayload::AssistantMessage),
        EntryKind::AssistantReasoning => {
            serde_json::from_str::<Vec<ReasoningBlock>>(&entry.payload)
                .map_or_else(|_| malformed(entry), EntryPayload::AssistantReasoning)
        }
        EntryKind::PartialAssistant => payload_partial_assistant(&entry.payload)
            .map_or_else(|_| malformed(entry), EntryPayload::PartialAssistant),
        EntryKind::ToolCall => serde_json::from_str::<ToolCall>(&entry.payload)
            .map_or_else(|_| malformed(entry), EntryPayload::ToolCall),
        EntryKind::ToolResult => serde_json::from_str::<ToolResult>(&entry.payload)
            .map(Box::new)
            .map_or_else(|_| malformed(entry), EntryPayload::ToolResult),
        EntryKind::TurnBoundary => EntryPayload::TurnBoundary,
        EntryKind::CompactionSummary => decode_summary(&entry.payload)
            .map_or_else(|_| malformed(entry), EntryPayload::CompactionSummary),
        EntryKind::SubtaskReport => payload_subtask_report(&entry.payload)
            .map_or_else(|_| malformed(entry), EntryPayload::SubtaskReport),
    }
}

fn malformed(entry: &MessageEntry) -> EntryPayload {
    EntryPayload::Malformed {
        kind: entry.kind,
        raw: entry.payload.clone(),
    }
}
