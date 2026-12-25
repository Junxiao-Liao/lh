use std::collections::HashMap;

use super::{RequestConstructionError, image_parts::load_images};
use crate::{
    agents::{payload_subtask_report, subtask_report_for_model},
    compaction::{MaskPlan, decode_summary, render_summary_message},
    entry_tree::{EntryKind, EntryOrdinal, MessageEntry, entry_text, payload_partial_assistant},
    project_state::ProjectStatePaths,
    provider::{ModelMessage, ReasoningBlock},
    tools::results::{OutputFiles, payload_tool_call, payload_tool_result, render_tool_result},
};

pub(crate) async fn conversation_messages(
    entries: &[MessageEntry],
    output_files: &OutputFiles,
    project: &ProjectStatePaths,
    mask: &MaskPlan,
    changed_at: Option<EntryOrdinal>,
) -> Result<Vec<ModelMessage>, RequestConstructionError> {
    let mut messages = Vec::with_capacity(entries.len());
    let mut call_ids: HashMap<String, EntryOrdinal> = HashMap::new();
    for entry in entries {
        let ordinal = entry.ordinal;
        let message = match entry.kind {
            EntryKind::UserMessage => ModelMessage::User {
                text: entry_text(entry)?,
            },
            EntryKind::AssistantMessage => ModelMessage::Assistant {
                text: entry_text(entry)?,
            },
            EntryKind::AssistantReasoning => {
                let mut blocks: Vec<ReasoningBlock> = serde_json::from_str(&entry.payload)
                    .map_err(|_| RequestConstructionError::InvalidTranscript { ordinal })?;
                if changed_at.is_some_and(|changed_at| ordinal <= changed_at) {
                    blocks.retain(|block| !block.is_bound_to_earlier_messages());
                }
                if blocks.is_empty() {
                    continue;
                }
                ModelMessage::AssistantReasoning { blocks }
            }
            EntryKind::PartialAssistant => {
                let partial = payload_partial_assistant(&entry.payload)
                    .map_err(|_| RequestConstructionError::InvalidTranscript { ordinal })?;
                if partial.text.trim().is_empty() {
                    continue;
                }
                ModelMessage::Assistant {
                    text: format!("{}\n[interrupted]", partial.text),
                }
            }
            EntryKind::ToolCall => {
                let call = payload_tool_call(&entry.payload)
                    .map_err(|_| RequestConstructionError::InvalidTranscript { ordinal })?;
                call_ids.insert(call.call_id.clone(), ordinal);
                ModelMessage::AssistantToolCall { call }
            }
            EntryKind::ToolResult => {
                let result = payload_tool_result(&entry.payload)
                    .map_err(|_| RequestConstructionError::InvalidTranscript { ordinal })?
                    .with_output_file_resolved_in(project);
                if call_ids.remove(&result.call_id).is_none() {
                    return Err(RequestConstructionError::InvalidTranscript { ordinal });
                }
                let text = mask
                    .masked_text(&result)
                    .unwrap_or_else(|| render_tool_result(&result));
                ModelMessage::ToolResult {
                    call_id: result.call_id.clone(),
                    text,
                    images: load_images(&result, output_files, project).await,
                }
            }
            EntryKind::SubtaskReport => {
                let report = payload_subtask_report(&entry.payload)
                    .map_err(|_| RequestConstructionError::InvalidTranscript { ordinal })?
                    .with_output_file_resolved_in(project);
                ModelMessage::User {
                    text: subtask_report_for_model(&report),
                }
            }
            EntryKind::CompactionSummary => {
                let payload = decode_summary(&entry.payload)
                    .map_err(|_| RequestConstructionError::InvalidTranscript { ordinal })?;
                ModelMessage::User {
                    text: render_summary_message(&payload),
                }
            }
            EntryKind::TurnBoundary => continue,
        };
        messages.push(message);
    }
    if let Some((_, ordinal)) = call_ids.iter().min_by_key(|(_, ordinal)| ordinal.0) {
        return Err(RequestConstructionError::InvalidTranscript { ordinal: *ordinal });
    }
    Ok(messages)
}
