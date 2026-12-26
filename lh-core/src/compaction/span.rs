use std::collections::BTreeSet;

use super::summary::decode_summary;
use crate::agents::payload_subtask_report;
use crate::{
    entry_tree::{EntryKind, MessageEntry, entry_text, payload_partial_assistant},
    provider::estimate_text_tokens,
    tools::results::{payload_tool_call, payload_tool_result, render_tool_result},
};

const TOKENS_OF_AN_IMAGE: u64 = 1200;

pub(crate) fn estimate_entries<'a>(entries: impl IntoIterator<Item = &'a MessageEntry>) -> u64 {
    entries.into_iter().map(entry_tokens).sum()
}

fn entry_tokens(entry: &MessageEntry) -> u64 {
    match entry.kind {
        EntryKind::UserMessage | EntryKind::AssistantMessage => {
            entry_text(entry).map_or(0, |text| estimate_text_tokens(&text))
        }
        EntryKind::PartialAssistant => payload_partial_assistant(&entry.payload)
            .map_or(0, |partial| estimate_text_tokens(&partial.text)),
        EntryKind::ToolCall => payload_tool_call(&entry.payload).map_or(0, |call| {
            estimate_text_tokens(&call.tool_name) + estimate_text_tokens(&call.arguments)
        }),
        EntryKind::ToolResult => payload_tool_result(&entry.payload).map_or(0, |result| {
            estimate_text_tokens(&render_tool_result(&result))
                + (result.image.iter().count() + result.images.len()) as u64 * TOKENS_OF_AN_IMAGE
        }),
        EntryKind::CompactionSummary => decode_summary(&entry.payload)
            .map_or(0, |payload| estimate_text_tokens(&payload.summary)),
        EntryKind::SubtaskReport => payload_subtask_report(&entry.payload).map_or(0, |report| {
            estimate_text_tokens(&report.task) + estimate_text_tokens(&report.report)
        }),
        EntryKind::TurnBoundary | EntryKind::AssistantReasoning => 0,
    }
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

pub(crate) fn tail_start(entries: &[MessageEntry], tail_budget: u64) -> usize {
    let mut tail = 0u64;
    let mut start = entries.len();
    for (index, entry) in entries.iter().enumerate().rev() {
        tail += entry_tokens(entry);
        if tail > tail_budget {
            break;
        }
        start = index;
    }
    start
}
