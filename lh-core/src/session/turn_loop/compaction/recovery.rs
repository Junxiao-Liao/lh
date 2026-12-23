use crate::{
    entry_tree::{EntryKind, EntryOrdinal, EntryTree, EntryTreeError, MessageEntry},
    provider::ToolCall,
    store::TimestampMs,
    tools::{
        lost_tool_result,
        results::{payload_tool_call, payload_tool_result, tool_result_payload},
    },
};

use crate::session::turn_loop::error::TurnLoopError;

pub(crate) async fn reconcile_lost_results(
    entry_tree: &EntryTree,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<(), TurnLoopError> {
    let Some(leaf) = entry_tree
        .active_leaf()
        .await
        .map_err(TurnLoopError::EntryTree)?
    else {
        return Ok(());
    };
    let tail = incomplete_turn_entries(entry_tree, leaf).await?;
    for call in dangling_calls(&tail) {
        let payload = tool_result_payload(&lost_tool_result(&call))
            .map_err(|source| TurnLoopError::PayloadEncode { source })?;
        entry_tree
            .append(EntryKind::ToolResult, &payload, now())
            .await
            .map_err(TurnLoopError::EntryTree)?;
    }
    Ok(())
}

async fn incomplete_turn_entries(
    entry_tree: &EntryTree,
    leaf: EntryOrdinal,
) -> Result<Vec<MessageEntry>, TurnLoopError> {
    let mut walked = Vec::new();
    let mut current = Some(leaf);
    while let Some(ordinal) = current {
        let entry = entry_tree
            .entry(ordinal)
            .await
            .map_err(TurnLoopError::EntryTree)?
            .ok_or(TurnLoopError::EntryTree(
                EntryTreeError::InvalidTranscript { ordinal },
            ))?;
        current = entry.parent;
        if entry.kind == EntryKind::TurnBoundary {
            break;
        }
        walked.push(entry);
    }
    walked.reverse();
    Ok(walked)
}

fn dangling_calls(entries: &[MessageEntry]) -> Vec<ToolCall> {
    let mut answered = std::collections::HashSet::new();
    for entry in entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::ToolResult)
    {
        if let Ok(result) = payload_tool_result(&entry.payload) {
            answered.insert(result.call_id);
        }
    }
    entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::ToolCall)
        .filter_map(|entry| payload_tool_call(&entry.payload).ok())
        .filter(|call| !answered.contains(&call.call_id))
        .collect()
}
