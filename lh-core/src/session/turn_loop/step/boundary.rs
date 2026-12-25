use crate::{
    entry_tree::EntryOrdinal,
    session::turn_loop::{
        compaction_pass::{self, CompactionOutcome, Trigger},
        engine::SessionEngine,
        error::TurnLoopError,
    },
    session_events::SessionEvent,
    store::TimestampMs,
};

pub(super) async fn compact_at_boundary(
    engine: &SessionEngine,
    boundary: EntryOrdinal,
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
    let outcome = compaction_pass::run_pass(engine, boundary, trigger, now).await?;
    if let CompactionOutcome::Failed { reason } = outcome {
        engine
            .events
            .emit(SessionEvent::CompactionFailed { message: reason });
    }
    Ok(())
}
