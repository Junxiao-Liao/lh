use std::collections::BTreeSet;

use super::summary::decode_summary;
use crate::agents::payload_subtask_report;
use crate::{
    entry_tree::{EntryKind, EntryOrdinal, MessageEntry, entry_text, payload_partial_assistant},
    provider::estimate_text_tokens,
    tools::results::{payload_tool_call, payload_tool_result, render_tool_result},
};

pub(crate) struct Cut {
    pub summarize_through: EntryOrdinal,
    pub keep_from: EntryOrdinal,
}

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
                + if result.image.is_some() { 1200 } else { 0 }
        }),
        EntryKind::CompactionSummary => decode_summary(&entry.payload)
            .map_or(0, |payload| estimate_text_tokens(&payload.summary)),
        EntryKind::SubtaskReport => payload_subtask_report(&entry.payload).map_or(0, |report| {
            estimate_text_tokens(&report.task) + estimate_text_tokens(&report.report)
        }),
        EntryKind::TurnBoundary | EntryKind::AssistantReasoning => 0,
    }
}

pub(crate) fn select_cut(entries: &[MessageEntry], tail_budget: u64) -> Option<Cut> {
    let tokens: Vec<u64> = entries.iter().map(entry_tokens).collect();
    let mut tail = 0u64;
    let mut candidate = entries.len();
    for (index, &entry_token) in tokens.iter().enumerate().rev() {
        if tail + entry_token > tail_budget {
            break;
        }
        tail += entry_token;
        candidate = index;
    }
    let mut open_calls: BTreeSet<String> = BTreeSet::new();
    for (index, entry) in entries.iter().enumerate() {
        if index >= candidate && open_calls.is_empty() && entry.kind != EntryKind::ToolResult {
            let prev = index.checked_sub(1).and_then(|i| entries.get(i))?;
            return Some(Cut {
                summarize_through: prev.ordinal,
                keep_from: entry.ordinal,
            });
        }
        match entry.kind {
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
            _ => {}
        }
    }
    None
}
