use crate::{
    entry_tree::EntryOrdinal,
    provider::{ProviderError, ProviderErrorKind},
    session::turn_loop::{
        compaction_pass::{self, CompactionOutcome},
        compaction_plan::{OverflowCut, Trigger},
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
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    let trigger = match pending {
        Some(instructions) => Trigger::Manual(instructions),
        None => Trigger::TurnEnd,
    };
    compact(engine, boundary, trigger, None, now).await;
}

const STEPS_WITHOUT_A_TRY_AFTER_A_FAILURE: u32 = 3;
const MOST_CUTS_FOR_ONE_REQUEST: u32 = 2;

pub(super) struct TurnCompaction {
    turn_start: EntryOrdinal,
    steps_without_a_try: u32,
    cuts_for_this_request: u32,
}

impl TurnCompaction {
    pub(super) fn of_turn_from(turn_start: EntryOrdinal) -> Self {
        Self {
            turn_start,
            steps_without_a_try: 0,
            cuts_for_this_request: 0,
        }
    }

    pub(super) fn can_recover_from(&self, error: &ProviderError) -> bool {
        error.kind == ProviderErrorKind::ContextLengthExceeded
            && self.cuts_for_this_request < MOST_CUTS_FOR_ONE_REQUEST
    }

    pub(super) async fn after_overflow(
        &mut self,
        engine: &SessionEngine,
        now: Clock<'_>,
    ) -> Option<EntryOrdinal> {
        let leaf = engine.entry_tree.active_leaf().await.ok().flatten()?;
        while self.cuts_for_this_request < MOST_CUTS_FOR_ONE_REQUEST {
            let cut = match self.cuts_for_this_request {
                0 => OverflowCut::KeepLatest,
                _ => OverflowCut::Everything,
            };
            self.cuts_for_this_request += 1;
            match compact(
                engine,
                leaf,
                Trigger::Overflow(cut),
                Some(self.turn_start),
                now,
            )
            .await
            {
                CompactionOutcome::Compacted { ordinal } => return Some(ordinal),
                CompactionOutcome::Stopped => return Some(leaf),
                CompactionOutcome::NothingToCompact => {}
                CompactionOutcome::Pending | CompactionOutcome::Failed { .. } => return None,
            }
        }
        None
    }

    pub(super) async fn before_step(
        &mut self,
        engine: &SessionEngine,
        leaf: EntryOrdinal,
        now: Clock<'_>,
    ) -> EntryOrdinal {
        self.cuts_for_this_request = 0;
        if self.steps_without_a_try > 0 {
            self.steps_without_a_try -= 1;
            return leaf;
        }
        match compact(
            engine,
            leaf,
            Trigger::WithinTurn,
            Some(self.turn_start),
            now,
        )
        .await
        {
            CompactionOutcome::Compacted { ordinal } => ordinal,
            CompactionOutcome::Failed { .. } => {
                self.steps_without_a_try = STEPS_WITHOUT_A_TRY_AFTER_A_FAILURE;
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
    running_since: Option<EntryOrdinal>,
    now: Clock<'_>,
) -> CompactionOutcome {
    let outcome = Box::pin(compaction_pass::run_pass(
        engine,
        leaf,
        trigger,
        running_since,
        now,
    ))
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
