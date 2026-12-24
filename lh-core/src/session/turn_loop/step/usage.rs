use crate::{
    entry_tree::EntryOrdinal,
    session::turn_loop::engine::SessionEngine,
    session_debug_log::DebugEventKind,
    session_events::{RequestKind, SessionEvent},
    store::TimestampMs,
};

pub(in crate::session::turn_loop) struct UsageRecordInput<'a> {
    pub usage_store: &'a crate::session::RequestUsages,
    pub kind: RequestKind,
    pub model: &'a str,
    pub leaf: Option<EntryOrdinal>,
    pub usage: Option<crate::provider::Usage>,
    pub duration_ms: u64,
    pub now: TimestampMs,
    pub emit_completed: bool,
}

pub(in crate::session::turn_loop) async fn record_usage_best_effort(
    engine: &SessionEngine,
    record: UsageRecordInput<'_>,
) {
    let UsageRecordInput {
        usage_store,
        kind,
        model,
        leaf,
        usage,
        duration_ms,
        now,
        emit_completed,
    } = record;
    if let Err(error) = usage_store
        .record(crate::session::UsageRecord {
            kind,
            model,
            leaf,
            usage,
            duration_ms,
            now,
        })
        .await
    {
        let message = error.to_string();
        engine.debug_log.record(
            now,
            DebugEventKind::Error {
                operation: "usage_record".to_owned(),
                context: Some(format!("{}:{model}", kind.as_str())),
                message: message.clone(),
            },
        );
        engine.events.emit(SessionEvent::Diagnostic {
            source: "usage".to_owned(),
            message,
        });
    }
    if emit_completed {
        engine.events.emit(SessionEvent::RequestCompleted {
            kind,
            usage,
            duration_ms,
        });
    }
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
        UsageRecordInput {
            usage_store: &engine.usage,
            kind: RequestKind::Turn,
            model,
            leaf: Some(leaf),
            usage,
            duration_ms,
            now,
            emit_completed: true,
        },
    )
    .await;
    if let Some(parent_usage) = &engine.parent_usage {
        record_usage_best_effort(
            engine,
            UsageRecordInput {
                usage_store: parent_usage,
                kind: RequestKind::Child,
                model,
                leaf: None,
                usage,
                duration_ms,
                now,
                emit_completed: false,
            },
        )
        .await;
    }
}
