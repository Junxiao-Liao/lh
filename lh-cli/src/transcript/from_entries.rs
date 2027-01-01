use lh_core::api::models::ReasoningBlock;
use lh_core::api::project_state::ProjectStatePaths;
use lh_core::api::session::{
    EntryKind, EntryPayload, MessageEntry, SessionNotice, TaskState, ToolOutcome, UserMessage,
    decode_entry, session_notice,
};
use rust_i18n::t;

use super::{block::Block, strings::SUBTASK_REPORT};

pub fn entries_to_blocks(entries: &[MessageEntry], project: &ProjectStatePaths) -> Vec<Block> {
    let mask = lh_core::api::session::plan_branch_mask(entries);
    let mut blocks = Vec::new();
    let mut pending_thinking = None;
    for entry in entries {
        let ultracode = entry_is_ultracode(entry);
        apply_entry(
            decode_entry(entry).with_output_files_resolved_in(project),
            ultracode,
            &mask,
            &mut pending_thinking,
            &mut blocks,
        );
    }
    flush_pending_thinking(&mut pending_thinking, &mut blocks);
    blocks
}

pub fn delivered_input_block(text: String, ultracode: bool) -> Block {
    session_notice(&text).map_or(Block::User { text, ultracode }, Block::Notice)
}

fn entry_is_ultracode(entry: &MessageEntry) -> bool {
    entry.kind == EntryKind::UserMessage
        && serde_json::from_str::<UserMessage>(&entry.payload)
            .is_ok_and(|message| message.ultracode)
}

pub fn subtask_report_block(agent: &str, status: TaskState, report: String) -> Block {
    Block::Notice(SessionNotice {
        title: t!(SUBTASK_REPORT, agent = agent, status = status.as_str()).to_string(),
        excerpt: report.clone(),
        body: report,
    })
}

fn apply_entry(
    payload: EntryPayload,
    ultracode: bool,
    mask: &lh_core::api::session::MaskPlan,
    pending_thinking: &mut Option<String>,
    blocks: &mut Vec<Block>,
) {
    match payload {
        EntryPayload::AssistantReasoning(reasoning_blocks) => {
            if let Some(text) = reasoning_text(&reasoning_blocks) {
                match pending_thinking {
                    Some(existing) => {
                        existing.push_str("\n\n");
                        existing.push_str(&text);
                    }
                    None => *pending_thinking = Some(text),
                }
            }
        }
        EntryPayload::AssistantMessage(text) => {
            blocks.push(Block::Assistant {
                thinking: pending_thinking.take(),
                text,
                interrupted: false,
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
            blocks.push(Block::Assistant {
                thinking,
                text: partial.text,
                interrupted: true,
            });
        }
        EntryPayload::UserMessage(text) => {
            flush_pending_thinking(pending_thinking, blocks);
            blocks.push(delivered_input_block(text, ultracode));
        }
        EntryPayload::ToolCall(call) => {
            flush_pending_thinking(pending_thinking, blocks);
            let is_masked = mask.contains(&call.call_id);
            blocks.push(Block::Tool {
                call_id: call.call_id,
                tool_name: call.tool_name,
                operation: call.arguments,
                outcome: Some(ToolOutcome::Unknown),
                duration_ms: None,
                output: None,
                output_file: None,
                live_tail: None,
                masked: is_masked,
            });
        }
        EntryPayload::ToolResult(result) => {
            flush_pending_thinking(pending_thinking, blocks);
            if let Some(Block::Tool {
                outcome,
                duration_ms,
                output,
                output_file,
                masked,
                ..
            }) = blocks
                .iter_mut()
                .rev()
                .find(|block| block.tool_call_id() == Some(result.call_id.as_str()))
            {
                *outcome = Some(result.outcome());
                *duration_ms = result.duration_ms;
                *output_file = result.file_with_more_output().map(|file| file.path.clone());
                *output = result.bounded_output;
                *masked = mask.contains(&result.call_id);
            }
        }
        EntryPayload::SubtaskReport(report) => {
            flush_pending_thinking(pending_thinking, blocks);
            blocks.push(subtask_report_block(
                &report.agent,
                report.status,
                report.report,
            ));
        }
        EntryPayload::CompactionSummary(_) => {
            flush_pending_thinking(pending_thinking, blocks);
            blocks.push(Block::CompactionDivider);
        }
        EntryPayload::TurnBoundary | EntryPayload::Malformed { .. } => {
            flush_pending_thinking(pending_thinking, blocks);
        }
    }
}

pub fn show_as_running(blocks: &mut [Block]) {
    match blocks.last_mut() {
        Some(Block::Assistant { interrupted, .. }) => *interrupted = false,
        Some(Block::Tool { outcome, .. }) if *outcome == Some(ToolOutcome::Unknown) => {
            *outcome = None;
        }
        _ => {}
    }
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
            interrupted: false,
        });
    }
}
