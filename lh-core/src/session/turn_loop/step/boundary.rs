use crate::{
    entry_tree::{EntryKind, EntryOrdinal, MessageEntry, text_payload},
    session::turn_loop::{
        compaction_pass::{self, CompactionOutcome, Trigger},
        engine::SessionEngine,
        error::TurnLoopError,
        request_assembly::{chain_entries, chain_root},
    },
    session_debug_log::DebugEventKind,
    session_events::SessionEvent,
    store::TimestampMs,
};

pub(super) async fn context_start(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
    now: TimestampMs,
) -> Result<EntryOrdinal, TurnLoopError> {
    let open = engine
        .live_contexts
        .open_live_context()
        .await
        .map_err(TurnLoopError::LiveContext)?;
    let floor = open
        .as_ref()
        .map(|context| context.start_entry)
        .unwrap_or(EntryOrdinal(0));
    let entries = chain_entries(engine, leaf, floor).await?;
    let latest_summary = entries
        .iter()
        .rev()
        .find(|entry| entry.kind == EntryKind::CompactionSummary)
        .map(|entry| entry.ordinal);
    if let Some(open) = open {
        if let Some(summary) = latest_summary.filter(|summary| *summary > open.start_entry) {
            engine
                .live_contexts
                .complete(open.sequence, now)
                .await
                .map_err(TurnLoopError::LiveContext)?;
            engine
                .live_contexts
                .start(summary, ContextReason::Compaction, now)
                .await
                .map_err(TurnLoopError::LiveContext)?;
            engine.context_cache.invalidate_branch();
            return Ok(summary);
        }
        return Ok(open.start_entry);
    }
    if let Some(summary) = latest_summary {
        engine
            .live_contexts
            .start(summary, ContextReason::Compaction, now)
            .await
            .map_err(TurnLoopError::LiveContext)?;
        engine.context_cache.invalidate_branch();
        return Ok(summary);
    }
    let root = chain_root(&engine.entry_tree, leaf).await?;
    engine
        .live_contexts
        .start(root, ContextReason::Creation, now)
        .await
        .map_err(TurnLoopError::LiveContext)?;
    Ok(root)
}

pub(super) async fn compact_at_boundary(
    engine: &SessionEngine,
    boundary: EntryOrdinal,
    start: EntryOrdinal,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<(), TurnLoopError> {
    let pending = engine
        .pending_compaction
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take();
    let trigger = match pending {
        Some(instructions) => Trigger::Manual(instructions),
        None => Trigger::Auto,
    };
    let outcome = compaction_pass::run_pass(engine, boundary, start, trigger, now).await?;
    if let CompactionOutcome::Failed { reason } = outcome {
        engine
            .events
            .emit(SessionEvent::CompactionFailed { message: reason });
    }
    Ok(())
}

