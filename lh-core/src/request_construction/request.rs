use std::collections::HashMap;

use super::{
    RequestConstructionError, image_parts::with_stored_image,
    memory_section::render_memory_section, plan_section::render_plan_section,
};
use crate::{
    agents::{payload_subtask_report, subtask_report_for_model},
    compaction::{MaskPlan, decode_summary, render_summary_message},
    entry_tree::{EntryKind, EntryOrdinal, MessageEntry, entry_text, payload_partial_assistant},
    project_memory::MemoryIndex,
    project_state::ProjectStatePaths,
    provider::{ModelMessage, ModelRequest},
    session_plan::PlanEntry,
    tools::results::{OutputFiles, payload_tool_call, payload_tool_result, render_tool_result},
};

pub(crate) struct PrefixSections<'a> {
    pub extra_system_sections: &'a [String],
    pub skills: Option<&'a str>,
    pub mcp: Option<&'a str>,
    pub memory: &'a MemoryIndex,
    pub plan: &'a [PlanEntry],
    pub agent_prompt: Option<&'a str>,
}

pub(crate) async fn build_from_entries(
    entries: &[MessageEntry],
    output_files: &OutputFiles,
    project: &ProjectStatePaths,
    sections: &PrefixSections<'_>,
    mask: &MaskPlan,
) -> Result<ModelRequest, RequestConstructionError> {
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
                let blocks: Vec<crate::provider::ReasoningBlock> =
                    serde_json::from_str(&entry.payload)
                        .map_err(|_| RequestConstructionError::InvalidTranscript { ordinal })?;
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
                let text = if mask.contains(&result.call_id) {
                    mask.masked_text(&result)
                } else {
                    render_tool_result(&result)
                };
                let (text, images) = with_stored_image(text, &result, output_files, project).await;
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
    if let Some((_, ordinal)) = call_ids.iter().min_by_key(|(_, ordinal)| ordinal.0) {
        return Err(RequestConstructionError::InvalidTranscript { ordinal: *ordinal });
    }
    Ok(ModelRequest {
        system: system_sections(sections),
        messages,
        ..Default::default()
    })
}

fn system_sections(sections: &PrefixSections<'_>) -> Vec<String> {
    let mut system = Vec::new();
    if let Some(prompt) = sections.agent_prompt {
        system.push(prompt.to_owned());
        if !sections.memory.is_empty() {
            system.push(render_memory_section(sections.memory));
        }
    } else {
        system.extend_from_slice(sections.extra_system_sections);
        if let Some(skills) = sections.skills {
            system.push(skills.to_owned());
        }
        if let Some(mcp) = sections.mcp {
            system.push(mcp.to_owned());
        }
        if !sections.memory.is_empty() {
            system.push(render_memory_section(sections.memory));
        }
        if !sections.plan.is_empty() {
            system.push(render_plan_section(sections.plan));
        }
    }
    system
}
