//! Cut selection: the tail kept verbatim and the span summarized. A cut never
//! splits a tool call from its result and never lands on a tool result.

use std::collections::BTreeSet;

use super::summary::decode_summary;
use crate::agents::payload_subtask_report;
use crate::{
    entry_tree::{EntryKind, EntryOrdinal, MessageEntry, entry_text},
    provider::estimate_text_tokens,
    tools::results::{payload_tool_call, payload_tool_result, render_tool_result},
};

pub struct Cut {
    pub summarize_through: EntryOrdinal,
    pub keep_from: EntryOrdinal,
}

pub fn estimate_entries(entries: &[MessageEntry]) -> u64 {
    entries.iter().map(entry_tokens).sum()
}

fn entry_tokens(entry: &MessageEntry) -> u64 {
    match entry.kind {
        EntryKind::UserMessage | EntryKind::AssistantMessage => entry_text(entry)
            .map(|text| estimate_text_tokens(&text))
            .unwrap_or(0),
        EntryKind::ToolCall => payload_tool_call(&entry.payload)
            .map(|call| {
                estimate_text_tokens(&call.tool_name) + estimate_text_tokens(&call.arguments)
            })
            .unwrap_or(0),
        EntryKind::ToolResult => payload_tool_result(&entry.payload)
            .map(|result| {
                estimate_text_tokens(&render_tool_result(&result))
                    + if result.image.is_some() { 1200 } else { 0 }
            })
            .unwrap_or(0),
        EntryKind::CompactionSummary => decode_summary(&entry.payload)
            .map(|payload| estimate_text_tokens(&payload.summary))
            .unwrap_or(0),
        EntryKind::SubtaskReport => payload_subtask_report(&entry.payload)
            .map(|report| {
                estimate_text_tokens(&report.task) + estimate_text_tokens(&report.report)
            })
            .unwrap_or(0),
        EntryKind::TurnBoundary | EntryKind::AssistantReasoning => 0,
    }
}

/// `entries` is the active chain from the context start in ordinal order.
/// Returns the earliest pair-balanced cut whose kept tail fits the budget,
/// or `None` when nothing can be summarized.
pub fn select_cut(entries: &[MessageEntry], tail_budget: u64) -> Option<Cut> {
    let tokens: Vec<u64> = entries.iter().map(entry_tokens).collect();
    let mut tail = 0u64;
    let mut candidate = entries.len();
    for index in (0..entries.len()).rev() {
        if tail + tokens[index] > tail_budget {
            break;
        }
        tail += tokens[index];
        candidate = index;
    }
    let mut open_calls: BTreeSet<String> = BTreeSet::new();
    for (index, entry) in entries.iter().enumerate() {
        if index >= candidate && open_calls.is_empty() && entry.kind != EntryKind::ToolResult {
            if index == 0 {
                return None;
            }
            return Some(Cut {
                summarize_through: entries[index - 1].ordinal,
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