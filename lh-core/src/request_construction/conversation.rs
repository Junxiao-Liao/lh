use super::{RequestConstructionError, image_parts::with_stored_images};
use crate::{
    agents::{payload_subtask_report, subtask_report_for_model},
    compaction::{MaskPlan, decode_summary, render_summary_message},
    entry_tree::{
        EntryKind, EntryOrdinal, MessageEntry, entry_text, entry_text_for_model,
        payload_partial_assistant,
    },
    project_state::ProjectStatePaths,
    prompts::prompt_text,
    provider::{ModelMessage, ReasoningBlock},
    tools::results::{OutputFiles, payload_tool_call, payload_tool_result, render_tool_result},
};

const RUNNING_CALL: &str = include_str!("../../prompts/sections/running_call.md");

pub(crate) async fn conversation_messages(
    entries: &[MessageEntry],
    output_files: &OutputFiles,
    project: &ProjectStatePaths,
    mask: &MaskPlan,
    changed_at: Option<EntryOrdinal>,
) -> Result<Vec<ModelMessage>, RequestConstructionError> {
    let mut messages = Vec::with_capacity(entries.len());
    let mut running_calls: Vec<String> = Vec::new();
    for entry in entries {
        let ordinal = entry.ordinal;
        let message = match entry.kind {
            EntryKind::UserMessage => ModelMessage::User {
                text: entry_text_for_model(entry)?,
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
                running_calls.push(call.call_id.clone());
                ModelMessage::AssistantToolCall { call }
            }
            EntryKind::ToolResult => {
                let result = payload_tool_result(&entry.payload)
                    .map_err(|_| RequestConstructionError::InvalidTranscript { ordinal })?
                    .with_output_file_resolved_in(project);
                let answered = running_calls
                    .iter()
                    .position(|call_id| *call_id == result.call_id)
                    .ok_or(RequestConstructionError::InvalidTranscript { ordinal })?;
                running_calls.remove(answered);
                let text = mask
                    .masked_text(&result)
                    .unwrap_or_else(|| render_tool_result(&result));
                let (text, images) = with_stored_images(text, &result, output_files, project).await;
                ModelMessage::ToolResult {
                    call_id: result.call_id.clone(),
                    text,
                    images,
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
    messages.extend(
        running_calls
            .into_iter()
            .map(|call_id| ModelMessage::ToolResult {
                call_id,
                text: prompt_text(RUNNING_CALL).to_owned(),
                images: Vec::new(),
            }),
    );
    Ok(messages)
}
