use crate::{
    diagnostics::ErrorRecord,
    entry_tree::EntryOrdinal,
    session::{
        RequestUsages, UsageRecord,
        turn_loop::{compaction_pass::model_window, engine::SessionEngine},
    },
    session_events::{RequestKind, SessionEvent},
    store::TimestampMs,
};

pub(in crate::session::turn_loop) async fn record_usage_best_effort(
    engine: &SessionEngine,
    record: UsageRecord<'_>,
) {
    if let Some(parent_usage) = &engine.parent_usage {
        let for_the_parent = UsageRecord {
            kind: RequestKind::Child,
            leaf: None,
            ..record
        };
        record_in(engine, parent_usage, for_the_parent).await;
    }
    record_in(engine, &engine.usage, record).await;
}

async fn record_in(engine: &SessionEngine, usage_store: &RequestUsages, record: UsageRecord<'_>) {
    let UsageRecord {
        kind,
        model,
        usage,
        duration_ms,
        ..
    } = record;
    if let Err(error) = usage_store.record(record).await {
        let message = error.to_string();
        ErrorRecord::new("session", "record_usage", &message)
            .in_session(&engine.session_id)
            .with_detail("request", kind.as_str())
            .with_detail("model", model)
            .send();
        engine.events.emit(SessionEvent::Diagnostic {
            source: "usage".to_owned(),
            message,
        });
    }
    engine.events.emit(SessionEvent::RequestCompleted {
        kind,
        usage,
        duration_ms,
    });
}

pub(super) async fn record_turn_usage_best_effort(
    engine: &SessionEngine,
    model: &str,
    leaf: EntryOrdinal,
    usage: Option<crate::provider::Usage>,
    duration_ms: u64,
    now: TimestampMs,
) {
    record_usage_best_effort(
        engine,
        UsageRecord {
            kind: RequestKind::Turn,
            model,
            leaf: Some(leaf),
            usage,
            duration_ms,
            now,
        },
    )
    .await;
    let used = usage
        .filter(|usage| usage.total_input() > 0)
        .map(|usage| usage.total_input() + usage.output);
    if let (Some(used), (Some(window), _)) = (used, model_window(engine).await) {
        engine
            .events
            .emit(SessionEvent::ContextUsed { used, window });
    }
}
