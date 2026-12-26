use crate::{
    entry_tree::EntryOrdinal,
    provider::{ProviderError, ProviderErrorKind},
    session::turn_loop::{
        compaction_pass::{self, CompactionOutcome},
        compaction_plan::Trigger,
        engine::SessionEngine,
        error::TurnLoopError,
    },
    session_debug_log::DebugEventKind,
    session_events::SessionEvent,
    store::TimestampMs,
};

type Clock<'a> = &'a mut (dyn FnMut() -> TimestampMs + Send);

pub(super) async fn compact_at_boundary(
    engine: &SessionEngine,
    boundary: EntryOrdinal,
    now: Clock<'_>,
) {
    let pending = engine
        .pending_compaction
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take();
    let trigger = match pending {
        Some(instructions) => Trigger::Manual(instructions),
        None => Trigger::TurnEnd,
    };
    compact(engine, boundary, trigger, now).await;
}

#[derive(Default)]
pub(super) struct TurnCompaction {
    failed: bool,
    recovering: bool,
}

impl TurnCompaction {
    pub(super) fn can_recover_from(&self, error: &ProviderError) -> bool {
        error.kind == ProviderErrorKind::ContextLengthExceeded && !self.recovering
    }

    pub(super) async fn after_overflow(
        &mut self,
        engine: &SessionEngine,
        leaf: EntryOrdinal,
        now: Clock<'_>,
    ) -> Option<EntryOrdinal> {
        self.recovering = true;
        match compact(engine, leaf, Trigger::Overflow, now).await {
            CompactionOutcome::Compacted { ordinal } => Some(ordinal),
            CompactionOutcome::Stopped => Some(leaf),
            _ => None,
        }
    }

    pub(super) async fn after_tools(
        &mut self,
        engine: &SessionEngine,
        leaf: EntryOrdinal,
        now: Clock<'_>,
    ) -> EntryOrdinal {
        self.recovering = false;
        if self.failed {
            return leaf;
        }
        match compact(engine, leaf, Trigger::WithinTurn, now).await {
            CompactionOutcome::Compacted { ordinal } => ordinal,
            CompactionOutcome::Failed { .. } => {
                self.failed = true;
                leaf
            }
            _ => leaf,
        }
    }
}

async fn compact(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
    trigger: Trigger,
    now: Clock<'_>,
) -> CompactionOutcome {
    let outcome = Box::pin(compaction_pass::run_pass(engine, leaf, trigger, now))
        .await
        .unwrap_or_else(|error| failure(engine, leaf, &error, now()));
    if let CompactionOutcome::Failed { reason } = &outcome {
        engine.events.emit(SessionEvent::CompactionFailed {
            message: reason.clone(),
        });
    }
    outcome
}

fn failure(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
    error: &TurnLoopError,
    now: TimestampMs,
) -> CompactionOutcome {
    let reason = error.to_string();
    engine.debug_log.record(
        now,
        DebugEventKind::Error {
            operation: "compact_in_turn".to_owned(),
            context: Some(format!("leaf={}", leaf.0)),
            message: reason.clone(),
        },
    );
    CompactionOutcome::Failed { reason }
}
