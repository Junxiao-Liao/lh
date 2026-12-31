use std::collections::BTreeSet;

use super::{mask::MaskPlan, summary::decode_summary};
use crate::agents::payload_subtask_report;
use crate::{
    entry_tree::{EntryKind, MessageEntry, entry_text_for_model, payload_partial_assistant},
    provider::{
        ReasoningBlock, TOKENS_AROUND_A_MESSAGE, TOKENS_OF_AN_IMAGE, estimate_reasoning_tokens,
        estimate_text_tokens,
    },
    tools::results::{payload_tool_call, payload_tool_result, render_tool_result},
};

pub(crate) fn estimate_entries<'a>(
    entries: impl IntoIterator<Item = &'a MessageEntry>,
    mask: &MaskPlan,
) -> u64 {
    entries
        .into_iter()
        .map(|entry| entry_tokens(entry, mask))
        .sum()
}

fn entry_tokens(entry: &MessageEntry, mask: &MaskPlan) -> u64 {
    let content = match entry.kind {
        EntryKind::UserMessage | EntryKind::AssistantMessage => {
            entry_text_for_model(entry).map_or(0, |text| estimate_text_tokens(&text))
        }
        EntryKind::PartialAssistant => payload_partial_assistant(&entry.payload)
            .map_or(0, |partial| estimate_text_tokens(&partial.text)),
        EntryKind::ToolCall => payload_tool_call(&entry.payload).map_or(0, |call| {
            estimate_text_tokens(&call.tool_name) + estimate_text_tokens(&call.arguments)
        }),
        EntryKind::ToolResult => payload_tool_result(&entry.payload).map_or(0, |result| {
            let shown = mask
                .masked_text(&result)
                .unwrap_or_else(|| render_tool_result(&result));
            estimate_text_tokens(&shown)
                + (result.image.iter().count() + result.images.len()) as u64 * TOKENS_OF_AN_IMAGE
        }),
        EntryKind::CompactionSummary => decode_summary(&entry.payload)
            .map_or(0, |payload| estimate_text_tokens(&payload.summary)),
        EntryKind::SubtaskReport => payload_subtask_report(&entry.payload).map_or(0, |report| {
            estimate_text_tokens(&report.task) + estimate_text_tokens(&report.report)
        }),
        EntryKind::AssistantReasoning => {
            serde_json::from_str::<Vec<ReasoningBlock>>(&entry.payload)
                .map_or(0, |blocks| estimate_reasoning_tokens(&blocks))
        }
        EntryKind::TurnBoundary => return 0,
    };
    content + TOKENS_AROUND_A_MESSAGE
}

pub(crate) fn step_starts(entries: &[MessageEntry]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut open_calls: BTreeSet<String> = BTreeSet::new();
    let mut follows_reasoning = false;
    for (index, entry) in entries.iter().enumerate() {
        let continues_step = follows_reasoning
            && matches!(
                entry.kind,
                EntryKind::AssistantMessage | EntryKind::PartialAssistant | EntryKind::ToolCall
            );
        if index > 0
            && open_calls.is_empty()
            && !continues_step
            && entry.kind != EntryKind::ToolResult
        {
            starts.push(index);
        }
        match entry.kind {
            EntryKind::AssistantReasoning => follows_reasoning = true,
            EntryKind::UserMessage
            | EntryKind::TurnBoundary
            | EntryKind::CompactionSummary
            | EntryKind::SubtaskReport => follows_reasoning = false,
            EntryKind::ToolCall => {
                if let Ok(call) = payload_tool_call(&entry.payload) {
                    open_calls.insert(call.call_id);
                }
            }
            EntryKind::ToolResult => {
                if let Ok(result) = payload_tool_result(&entry.payload) {
                    open_calls.remove(&result.call_id);
                }
            }
            EntryKind::AssistantMessage | EntryKind::PartialAssistant => {}
        }
    }
    starts
}

pub(crate) fn tail_start(entries: &[MessageEntry], tail_budget: u64, mask: &MaskPlan) -> usize {
    let mut tail = 0u64;
    let mut start = entries.len();
    for (index, entry) in entries.iter().enumerate().rev() {
        tail += entry_tokens(entry, mask);
        if tail > tail_budget {
            break;
        }
        start = index;
    }
    start
}
