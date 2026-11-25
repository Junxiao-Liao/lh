use std::{collections::HashMap, path::Path};

use super::{
    RequestConstructionError,
    image_parts::load_images, memory_section::render_memory_section,
    plan_section::render_plan_section,
};
use crate::{
    agents::{payload_subtask_report, render_subtask_report},
    compaction::{MaskPlan, decode_summary, masked_text, render_summary_message},
    entry_tree::{EntryKind, EntryOrdinal, EntryTree, entry_text},
    project_memory::MemoryIndex,
    provider::{ModelMessage, ModelRequest},
    session_plan::PlanEntry,
    tools::results::{OutputFiles, payload_tool_call, payload_tool_result, render_tool_result},
};

/// The prefix sections of one request. A child request carries only its agent
/// prompt: no parent memory index, plan or catalog crosses into it.
pub struct PrefixSections<'a> {
    pub memory: &'a MemoryIndex,
    pub plan: &'a [PlanEntry],
    pub catalog: Option<&'a str>,
    pub agent_prompt: Option<&'a str>,
}

#[allow(clippy::too_many_arguments)]
pub async fn build(
    entry_tree: &EntryTree,
    output_files: &OutputFiles,
    workspace_root: &Path,
    leaf: EntryOrdinal,
    start: EntryOrdinal,
    sections: &PrefixSections<'_>,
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
                text: entry_text(&entry)?,
            },
            EntryKind::AssistantMessage => ModelMessage::Assistant {
                text: entry_text(&entry)?,
            },
            EntryKind::AssistantReasoning => {
                let blocks: Vec<crate::provider::ReasoningBlock> =
                    serde_json::from_str(&entry.payload)
                        .map_err(|_| RequestConstructionError::InvalidTranscript { ordinal })?;
                ModelMessage::AssistantReasoning { blocks }
            }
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
            EntryKind::SubtaskReport => {
                let report = payload_subtask_report(&entry.payload)
                    .map_err(|_| RequestConstructionError::InvalidTranscript { ordinal })?;
                ModelMessage::User {
                    text: render_subtask_report(&report),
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
    if let Some(prompt) = sections.agent_prompt {
        system.push(prompt.to_owned());
    } else {
        if !sections.memory.is_empty() {
            system.push(render_memory_section(sections.memory));
        }
        if !sections.plan.is_empty() {
            system.push(render_plan_section(sections.plan));
        }
        if let Some(catalog) = sections.catalog {
            system.push(catalog.to_owned());
        }
    }
    Ok(ModelRequest {
        system,
        messages,
        ..Default::default()
    })
}
