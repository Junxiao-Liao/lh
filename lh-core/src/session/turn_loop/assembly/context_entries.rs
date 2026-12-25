use std::sync::Arc;

use crate::{
    compaction::decode_summary,
    entry_tree::{EntryKind, EntryOrdinal, MessageEntry},
    session::turn_loop::{context::ContextReason, engine::SessionEngine, error::TurnLoopError},
    store::TimestampMs,
};

pub(in crate::session::turn_loop) async fn context_entries(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
) -> Result<Arc<Vec<MessageEntry>>, TurnLoopError> {
    if let Some(entries) = engine.context_cache.entries_until(leaf) {
        return Ok(entries);
    }
    let entries = Arc::new(load_context_entries(engine, leaf).await?);
    engine
        .context_cache
        .store_entries(leaf, Arc::clone(&entries));
    Ok(entries)
}

pub(in crate::session::turn_loop) async fn active_context_entries(
    engine: &SessionEngine,
) -> Result<Arc<Vec<MessageEntry>>, TurnLoopError> {
    let leaf = engine
        .entry_tree
        .active_leaf()
        .await
        .map_err(TurnLoopError::EntryTree)?;
    match leaf {
        Some(leaf) => context_entries(engine, leaf).await,
        None => Ok(Arc::default()),
    }
}

pub(in crate::session::turn_loop) async fn record_context_start(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
    now: TimestampMs,
) -> Result<(), TurnLoopError> {
    let entries = context_entries(engine, leaf).await?;
    let Some(first) = entries.first() else {
        return Ok(());
    };
    if recorded_start(engine).await? == Some(first.ordinal) {
        return Ok(());
    }
    let reason = match first.kind {
        EntryKind::CompactionSummary => ContextReason::Compaction,
        _ => ContextReason::Creation,
    };
    engine
        .live_contexts
        .begin(first.ordinal, reason, now)
        .await
        .map_err(TurnLoopError::LiveContext)
}

async fn recorded_start(engine: &SessionEngine) -> Result<Option<EntryOrdinal>, TurnLoopError> {
    engine
        .live_contexts
        .open_start()
        .await
        .map_err(TurnLoopError::LiveContext)
}

async fn load_context_entries(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
) -> Result<Vec<MessageEntry>, TurnLoopError> {
    let mut branch = branch_since_recorded_start(engine, leaf).await?;
    let Some(summary_index) = branch
        .iter()
        .rposition(|entry| entry.kind == EntryKind::CompactionSummary)
    else {
        return Ok(branch);
    };
    let after_summary = branch.split_off(summary_index + 1);
    let Some(summary) = branch.pop() else {
        return Ok(after_summary);
    };
    let kept = entries_kept_by(engine, &summary).await?;
    Ok(std::iter::once(summary)
        .chain(kept)
        .chain(after_summary)
        .collect())
}

async fn branch_since_recorded_start(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
) -> Result<Vec<MessageEntry>, TurnLoopError> {
    if let Some(start) = recorded_start(engine).await? {
        let entries = branch_entries(engine, leaf, Some(start)).await?;
        if entries.first().is_some_and(|entry| entry.ordinal == start) {
            return Ok(entries);
        }
    }
    branch_entries(engine, leaf, None).await
}

async fn entries_kept_by(
    engine: &SessionEngine,
    summary: &MessageEntry,
) -> Result<Vec<MessageEntry>, TurnLoopError> {
    let (Some(parent), Ok(payload)) = (summary.parent, decode_summary(&summary.payload)) else {
        return Ok(Vec::new());
    };
    let covered_end = EntryOrdinal(payload.covered_end);
    let mut kept = branch_entries(engine, parent, Some(covered_end)).await?;
    kept.retain(|entry| entry.ordinal > covered_end && entry.kind != EntryKind::CompactionSummary);
    Ok(kept)
}

async fn branch_entries(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
    stop_at: Option<EntryOrdinal>,
) -> Result<Vec<MessageEntry>, TurnLoopError> {
    engine
        .entry_tree
        .branch_entries(leaf, stop_at)
        .await
        .map_err(TurnLoopError::EntryTree)
}
