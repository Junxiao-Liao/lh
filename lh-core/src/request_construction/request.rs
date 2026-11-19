use std::{collections::HashMap, path::Path};

use super::{
    RequestConstructionError, image_parts::load_images, memory_section::render_memory_section,
    plan_section::render_plan_section,
};
use crate::{
    compaction::{MaskPlan, decode_summary, masked_text, render_summary_message},
    entry_tree::{EntryKind, EntryOrdinal, EntryTree, entry_text},
    project_memory::MemoryIndex,
    provider::{ModelMessage, ModelRequest},
    session_plan::PlanEntry,
    tools::results::{OutputFiles, payload_tool_call, payload_tool_result, render_tool_result},
};

#[allow(clippy::too_many_arguments)]
pub async fn build(
    entry_tree: &EntryTree,
    output_files: &OutputFiles,
    workspace_root: &Path,
    leaf: EntryOrdinal,
    start: EntryOrdinal,
    plan: &[PlanEntry],
    memory: &MemoryIndex,
    mask: &MaskPlan,
) -> Result<ModelRequest, RequestConstructionError> {
    let mut walked = Vec::new();
    let mut current = Some(leaf);
    while let Some(ordinal) = current {
        if ordinal < start {
            break;
        }
        let entry = entry_tree
            .entry(ordinal)
            .await?
            .ok_or(RequestConstructionError::InvalidTranscript { ordinal })?;
        current = entry.parent;
        let message = match entry.kind {
            EntryKind::UserMessage => ModelMessage::User {
                text: entry_text(&entry)?.to_owned(),
            },
            EntryKind::AssistantMessage => ModelMessage::Assistant {
                text: entry_text(&entry)?.to_owned(),
            },
            EntryKind::ToolCall => {
                let call = payload_tool_call(&entry.payload)
                    .map_err(|_| RequestConstructionError::InvalidTranscript { ordinal })?;
                ModelMessage::AssistantToolCall { call }
            }
            EntryKind::ToolResult => {
                let result = payload_tool_result(&entry.payload)
                    .map_err(|_| RequestConstructionError::InvalidTranscript { ordinal })?;
                let text = if mask.contains(&result.call_id) {
                    masked_text(&result)
                } else {
                    render_tool_result(&result)
                };
                ModelMessage::ToolResult {
                    call_id: result.call_id.clone(),
                    text,
                    images: load_images(&result, output_files, workspace_root).await,
                }
            }
            EntryKind::CompactionSummary => {
                let payload = decode_summary(&entry.payload)
                    .map_err(|_| RequestConstructionError::InvalidTranscript { ordinal })?;
                ModelMessage::User {
                    text: render_summary_message(&payload),
                }
            }
            _ => continue,
        };
        walked.push((ordinal, message));
    }
    walked.reverse();
    let mut messages = Vec::new();
    let mut call_ids: HashMap<String, EntryOrdinal> = HashMap::new();
    for (ordinal, message) in walked {
        match &message {
            ModelMessage::AssistantToolCall { call } => {
                call_ids.insert(call.call_id.clone(), ordinal);
            }
            ModelMessage::ToolResult { call_id, .. } if call_ids.remove(call_id).is_none() => {
                return Err(RequestConstructionError::InvalidTranscript { ordinal });
            }
            _ => {}
        }
        messages.push(message);
    }
    if let Some((_, ordinal)) = call_ids.iter().min_by_key(|(_, ordinal)| ordinal.0) {
        return Err(RequestConstructionError::InvalidTranscript { ordinal: *ordinal });
    }
    let mut system = Vec::new();
    if !memory.is_empty() {
        system.push(render_memory_section(memory));
    }
    if !plan.is_empty() {
        system.push(render_plan_section(plan));
    }
    Ok(ModelRequest {
        system,
        messages,
        ..Default::default()
    })
}
