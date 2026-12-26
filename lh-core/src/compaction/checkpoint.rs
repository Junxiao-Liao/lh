use std::collections::BTreeSet;

use crate::{
    entry_tree::{EntryKind, EntryOrdinal, MessageEntry},
    provider::estimate_text_tokens,
    tools::results::{payload_tool_call, payload_tool_result},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckpointFailure {
    LeafChanged,
    EmptySummary,
    SummaryNotSmaller,
    UnbalancedPairs,
}

pub(crate) fn validate_checkpoint(
    summary: &str,
    largest_summary: Option<u64>,
    planned_leaf: EntryOrdinal,
    current_leaf: EntryOrdinal,
    kept_entries: &[MessageEntry],
) -> Result<(), CheckpointFailure> {
    if planned_leaf != current_leaf {
        return Err(CheckpointFailure::LeafChanged);
    }
    if summary.trim().is_empty() {
        return Err(CheckpointFailure::EmptySummary);
    }
    if largest_summary.is_some_and(|largest| estimate_text_tokens(summary) >= largest) {
        return Err(CheckpointFailure::SummaryNotSmaller);
    }
    let mut open_calls: BTreeSet<String> = BTreeSet::new();
    for entry in kept_entries {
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
    if !open_calls.is_empty() {
        return Err(CheckpointFailure::UnbalancedPairs);
    }
    Ok(())
}
