use crate::{
    provider::ToolCall,
    session_store::{EntryKind, EntryOrdinal, MessageEntry, SessionStore, TimestampMs},
    tools::{lost_tool_result, payload_tool_call, payload_tool_result, tool_result_payload},
};

use super::error::RunnerError;

pub async fn reconcile_lost_results(
    store: &mut SessionStore,
    now: &mut dyn FnMut() -> TimestampMs,
) -> Result<(), RunnerError> {
    let Some(leaf) = store.metadata().await?.active_leaf else {
        return Ok(());
    };
    let tail = incomplete_turn_entries(store, leaf).await?;
    for call in dangling_calls(&tail) {
        let payload = tool_result_payload(&lost_tool_result(&call))
            .map_err(|source| RunnerError::PayloadEncode { source })?;
        store
            .append_entry(EntryKind::ToolResult, &payload, now())
            .await?;
    }
    Ok(())
}

async fn incomplete_turn_entries(
    store: &SessionStore,
    leaf: EntryOrdinal,
) -> Result<Vec<MessageEntry>, RunnerError> {
    let mut walked = Vec::new();
    let mut current = Some(leaf);
    while let Some(ordinal) = current {
        let entry = store
            .entry(ordinal)
            .await?
            .ok_or(RunnerError::InvalidTranscript { ordinal })?;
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use crate::session_store::{EntryKind, MessageEntry, TimestampMs};

    use super::*;

    fn entry(ordinal: i64, parent: Option<i64>, kind: EntryKind, payload: &str) -> MessageEntry {
        MessageEntry {
            ordinal: EntryOrdinal(ordinal),
            parent: parent.map(EntryOrdinal),
            kind,
            payload: payload.into(),
            created_at: TimestampMs(0),
        }
    }

    fn call(id: &str) -> String {
        format!(r#"{{"call_id":"{id}","tool_name":"bash","arguments":"{{}}"}}"#)
    }

    fn result(id: &str) -> String {
        format!(
            r#"{{"call_id":"{id}","tool_name":"bash","operation":"ls","execution_outcome":"completed","effect_outcome":"unknown"}}"#
        )
    }

    #[test]
    fn a_call_without_its_result_dangles() {
        let entries = [entry(2, Some(1), EntryKind::ToolCall, &call("a"))];
        let dangling = dangling_calls(&entries);
        assert_eq!(dangling.len(), 1);
        assert_eq!(dangling[0].call_id, "a");
    }

    #[test]
    fn an_answered_call_does_not_dangle() {
        let entries = [
            entry(2, Some(1), EntryKind::ToolCall, &call("a")),
            entry(3, Some(2), EntryKind::ToolResult, &result("a")),
        ];
        assert!(dangling_calls(&entries).is_empty());
    }

    #[test]
    fn a_corrupt_result_leaves_its_call_dangling() {
        let entries = [
            entry(2, Some(1), EntryKind::ToolCall, &call("a")),
            entry(3, Some(2), EntryKind::ToolResult, "{}"),
        ];
        let dangling = dangling_calls(&entries);
        assert_eq!(dangling.len(), 1);
        assert_eq!(dangling[0].call_id, "a");
    }
}
