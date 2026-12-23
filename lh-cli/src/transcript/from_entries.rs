use lh_core::api::models::ReasoningBlock;
use lh_core::api::session::{EntryPayload, MessageEntry, decode_entry};
use lh_core::api::tools::{ExecutionOutcome, Termination, ToolResult};

use super::block::{Block, SystemVisibility, ToolStatus};

pub fn entries_to_blocks(entries: &[MessageEntry]) -> Vec<Block> {
    let mask = lh_core::api::session::plan_mask(entries);
    let mut blocks: Vec<Block> = Vec::new();
    let mut pending_thinking: Option<String> = None;
    for entry in entries {
        match decode_entry(entry) {
            EntryPayload::AssistantReasoning(reasoning_blocks) => {
                if let Some(text) = reasoning_text(&reasoning_blocks) {
                    match &mut pending_thinking {
                        Some(existing) => {
                            existing.push_str("\n\n");
                            existing.push_str(&text);
                        }
                        None => pending_thinking = Some(text),
                    }
                }
            }
            EntryPayload::AssistantMessage(text) => {
                blocks.push(Block::Assistant {
                    thinking: pending_thinking.take(),
                    text,
                });
            }
            EntryPayload::PartialAssistant(partial) => {
                let thinking = if partial.thinking.trim().is_empty() {
                    pending_thinking.take()
                } else {
                    match pending_thinking.take() {
                        Some(existing) => Some(format!("{existing}\n\n{}", partial.thinking)),
                        None => Some(partial.thinking),
                    }
                };
                let tag = rust_i18n::t!(super::strings::INTERRUPTED_TAG);
                let text = if partial.text.trim().is_empty() {
                    tag.to_string()
                } else {
                    format!("{}\n{tag}", partial.text)
                };
                blocks.push(Block::Assistant { thinking, text });
            }
            EntryPayload::UserMessage(text) => {
                flush_pending_thinking(&mut pending_thinking, &mut blocks);
                if lh_core::api::tools::is_task_notification(&text) {
                    blocks.push(Block::System {
                        text,
                        visibility: SystemVisibility::SentToModel,
                    });
                } else {
                    blocks.push(Block::User { text });
                }
            }
            EntryPayload::ToolCall(call) => {
                flush_pending_thinking(&mut pending_thinking, &mut blocks);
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
                flush_pending_thinking(&mut pending_thinking, &mut blocks);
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
                flush_pending_thinking(&mut pending_thinking, &mut blocks);
                blocks.push(Block::System {
                    text: lh_core::api::agents::render_subtask_report(&report),
                    visibility: SystemVisibility::SentToModel,
                });
            }
            EntryPayload::CompactionSummary(_) => {
                flush_pending_thinking(&mut pending_thinking, &mut blocks);
                blocks.push(Block::System {
                    text: String::new(),
                    visibility: SystemVisibility::CompactionDivider,
                });
            }
            EntryPayload::TurnBoundary | EntryPayload::Malformed { .. } => {
                flush_pending_thinking(&mut pending_thinking, &mut blocks);
            }
        }
    }
    flush_pending_thinking(&mut pending_thinking, &mut blocks);
    blocks
}

fn reasoning_text(blocks: &[ReasoningBlock]) -> Option<String> {
    let text = blocks
        .iter()
        .filter_map(|block| block.text.as_deref())
        .filter(|text| !text.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    (!text.trim().is_empty()).then_some(text)
}

fn flush_pending_thinking(pending_thinking: &mut Option<String>, blocks: &mut Vec<Block>) {
    if let Some(thinking) = pending_thinking.take()
        && !thinking.trim().is_empty()
    {
        blocks.push(Block::Assistant {
            thinking: Some(thinking),
            text: String::new(),
        });
    }
}

fn append_child_facts(text: String, result: &ToolResult) -> String {
    match &result.child {
        Some(child) => format!(
            "{text}\n{}",
            rust_i18n::t!(
                super::strings::SUBAGENT_CHILD,
                agent = child.agent.as_str(),
                status = child.status.as_str(),
                id = child.child_id.as_str()
            )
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
