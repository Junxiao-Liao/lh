use lh_core::{EntryPayload, ExecutionOutcome, MessageEntry, Termination, ToolResult, decode_entry};

use super::block::{Block, SystemVisibility, ToolStatus};

pub fn entries_to_blocks(entries: &[MessageEntry]) -> Vec<Block> {
    let mask = lh_core::plan_mask(entries);
    let mut blocks: Vec<Block> = Vec::new();
    for entry in entries {
        match decode_entry(entry) {
            EntryPayload::UserMessage(text) => {
                if lh_core::is_task_notification(&text) {
                    blocks.push(Block::System {
                        text,
                        visibility: SystemVisibility::SentToModel,
                    });
                } else {
                    blocks.push(Block::User { text });
                }
            }
            EntryPayload::AssistantMessage(text) => {
                blocks.push(Block::Assistant {
                    thinking: None,
                    text,
                });
            }
            EntryPayload::ToolCall(call) => {
                let is_masked = mask.contains(&call.call_id);
                blocks.push(Block::Tool {
                    call_id: call.call_id,
                    tool_name: call.tool_name,
                    operation: call.arguments,
                    status: ToolStatus::Unknown,
                    duration_ms: 0,
                    output: None,
                    output_file: None,
                    live_tail: None,
                    masked: is_masked,
                });
            }
            EntryPayload::ToolResult(result) => {
                if let Some(Block::Tool {
                    status,
                    output,
                    output_file,
                    masked,
                    ..
                }) = blocks
                    .iter_mut()
                    .rev()
                    .find(|block| block.tool_call_id() == Some(result.call_id.as_str()))
                {
                    *status = reload_status(&result);
                    let text = result.bounded_output.clone();
                    *output = text.map(|text| append_child_facts(text, &result));
                    *output_file = result.output_file.map(|file| file.path);
                    *masked = mask.contains(&result.call_id);
                }
            }
            EntryPayload::SubtaskReport(report) => {
                blocks.push(Block::System {
                    text: lh_core::render_subtask_report(&report),
                    visibility: SystemVisibility::SentToModel,
                });
            }
            EntryPayload::CompactionSummary(_) => {
                blocks.push(Block::System {
                    text: String::new(),
                    visibility: SystemVisibility::CompactionDivider,
                });
            }
            EntryPayload::AssistantReasoning(_)
            | EntryPayload::TurnBoundary
            | EntryPayload::Malformed { .. } => {}
        }
    }
    blocks
}

fn append_child_facts(text: String, result: &ToolResult) -> String {
    match &result.child {
        Some(child) => format!(
            "{text}\n[subagent {} {}: child {}]",
            child.agent,
            child.status.as_str(),
            child.child_id.as_str()
        ),
        None => text,
    }
}

fn reload_status(result: &ToolResult) -> ToolStatus {
    if matches!(result.termination, Some(Termination::Interrupted)) {
        return ToolStatus::Interrupted;
    }
    match result.execution_outcome {
        ExecutionOutcome::Completed => ToolStatus::Completed,
        ExecutionOutcome::Running => ToolStatus::Background,
        ExecutionOutcome::Failed => ToolStatus::Failed,
        ExecutionOutcome::Rejected => ToolStatus::Rejected,
        ExecutionOutcome::Unknown => ToolStatus::Unknown,
    }
}
