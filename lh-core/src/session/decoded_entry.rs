use crate::{
    agents::{SubtaskReport, payload_subtask_report},
    compaction::{CompactionSummaryPayload, decode_summary},
    entry_tree::{EntryKind, MessageEntry, PartialAssistantPayload, payload_partial_assistant},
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

pub fn decode_entry(entry: &MessageEntry) -> EntryPayload {
    match entry.kind {
        EntryKind::UserMessage => serde_json::from_str::<String>(&entry.payload)
            .map(EntryPayload::UserMessage)
            .unwrap_or_else(|_| malformed(entry)),
        EntryKind::AssistantMessage => serde_json::from_str::<String>(&entry.payload)
            .map(EntryPayload::AssistantMessage)
            .unwrap_or_else(|_| malformed(entry)),
        EntryKind::AssistantReasoning => {
            serde_json::from_str::<Vec<ReasoningBlock>>(&entry.payload)
                .map(EntryPayload::AssistantReasoning)
                .unwrap_or_else(|_| malformed(entry))
        }
        EntryKind::PartialAssistant => payload_partial_assistant(&entry.payload)
            .map(EntryPayload::PartialAssistant)
            .unwrap_or_else(|_| malformed(entry)),
        EntryKind::ToolCall => serde_json::from_str::<ToolCall>(&entry.payload)
            .map(EntryPayload::ToolCall)
            .unwrap_or_else(|_| malformed(entry)),
        EntryKind::ToolResult => serde_json::from_str::<ToolResult>(&entry.payload)
            .map(Box::new)
            .map(EntryPayload::ToolResult)
            .unwrap_or_else(|_| malformed(entry)),
        EntryKind::TurnBoundary => EntryPayload::TurnBoundary,
        EntryKind::CompactionSummary => decode_summary(&entry.payload)
            .map(EntryPayload::CompactionSummary)
            .unwrap_or_else(|_| malformed(entry)),
        EntryKind::SubtaskReport => payload_subtask_report(&entry.payload)
            .map(EntryPayload::SubtaskReport)
            .unwrap_or_else(|_| malformed(entry)),
    }
}

fn malformed(entry: &MessageEntry) -> EntryPayload {
    EntryPayload::Malformed {
        kind: entry.kind,
        raw: entry.payload.clone(),
    }
}
