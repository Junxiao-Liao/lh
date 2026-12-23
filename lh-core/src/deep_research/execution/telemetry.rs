use rust_i18n::t;
use std::sync::Arc;

use crate::{
    provider::Usage,
    session_events::{
        DeepResearchRunState, DeepResearchSummary, EventSink, RequestKind, SessionEvent, StopReason,
    },
    store::TimestampMs,
};

use crate::deep_research::{
    budget::BudgetSnapshot,
    citation_check::ATTRIBUTION_NOTE,
    citation_types::VerificationReport,
    error::DeepResearchError,
    runner::DeepResearchUsageRecorder,
    store::DeepResearchStore,
    types::{DeepResearchOutcome, DeepResearchRunRecord},
};

pub(in crate::deep_research) async fn current_budget(
    store: &DeepResearchStore,
    run_record: &DeepResearchRunRecord,
) -> Result<BudgetSnapshot, DeepResearchError> {
    let steps = store.steps().await?;
    Ok(BudgetSnapshot::from_steps(
        run_record.token_budget,
        run_record.reserve_percent,
        run_record.max_tool_calls,
        &steps,
    ))
}

pub(in crate::deep_research) async fn emit_and_record_usage(
    events: &Arc<dyn EventSink>,
    usage_recorder: Option<&Arc<dyn DeepResearchUsageRecorder>>,
    model: &str,
    usage: Option<Usage>,
    duration_ms: u64,
    now: TimestampMs,
) {
    if let Some(recorder) = usage_recorder {
        recorder.record(model, usage, duration_ms, now).await;
    }
    events.emit(SessionEvent::RequestCompleted {
        kind: RequestKind::DeepResearch,
        usage,
        duration_ms,
    });
}

pub(in crate::deep_research) async fn emit_event(
    events: &Arc<dyn EventSink>,
    store: &DeepResearchStore,
    run_record: &DeepResearchRunRecord,
    phase: Option<&str>,
    started: bool,
) -> Result<(), DeepResearchError> {
    let budget = current_budget(store, run_record).await?;
    let passages = store.passages().await?;
    let summary = build_summary(run_record, phase, budget.tokens_spent, passages.len());
    if started {
        events.emit(SessionEvent::DeepResearchStarted {
            deep_research: summary,
        });
    } else {
        events.emit(SessionEvent::DeepResearchUpdated {
            deep_research: summary,
        });
    }
    Ok(())
}

pub(in crate::deep_research) fn build_summary(
    run_record: &DeepResearchRunRecord,
    phase: Option<&str>,
    tokens_spent: u64,
    passages_retained: usize,
) -> DeepResearchSummary {
    DeepResearchSummary {
        run_id: run_record.run_id.clone(),
        question: run_record.question.clone(),
        depth: run_record.depth,
        state: run_record.state,
        stop_reason: run_record.stop_reason,
        phase: phase.map(str::to_owned),
        round: run_record.current_round,
        tokens_spent,
        token_budget: run_record.token_budget,
        passages_retained,
    }
}

pub(in crate::deep_research) async fn finish_interrupted(
    events: &Arc<dyn EventSink>,
    store: &DeepResearchStore,
    run_record: &mut DeepResearchRunRecord,
    now: TimestampMs,
) -> Result<DeepResearchOutcome, DeepResearchError> {
    run_record.state = DeepResearchRunState::Interrupted;
    run_record.stop_reason = Some(StopReason::Interrupted);
    run_record.updated_at = now;
    run_record.ended_at = Some(now);
    store.update_run(run_record).await?;
    let budget = current_budget(store, run_record).await?;
    let passages = store.passages().await?;
    let summary = build_summary(
        run_record,
        Some("interrupted"),
        budget.tokens_spent,
        passages.len(),
    );
    events.emit(SessionEvent::DeepResearchCompleted {
        deep_research: summary,
        notification: t!(
            crate::deep_research::strings::NOTIFICATION_INTERRUPTED,
            run_id = run_record.run_id.as_str(),
            spent = budget.tokens_spent.to_string(),
            budget = run_record.token_budget.to_string(),
            passages = passages.len().to_string(),
            resume_id = run_record.run_id.as_str()
        )
        .to_string(),
    });
    Ok(DeepResearchOutcome {
        run_id: run_record.run_id.clone(),
        depth: run_record.depth,
        state: DeepResearchRunState::Interrupted,
        stop_reason: StopReason::Interrupted,
        tokens_spent: budget.tokens_spent,
        token_budget: run_record.token_budget,
        tool_calls: budget.tool_calls,
        passages_retained: passages.len(),
        report_markdown: String::new(),
        verification: VerificationReport {
            pass_number: 0,
            claims: Vec::new(),
            attribution_note: ATTRIBUTION_NOTE.to_owned(),
        },
    })
}

pub(in crate::deep_research) async fn finish_failed(
    events: &Arc<dyn EventSink>,
    store: &DeepResearchStore,
    run_record: &mut DeepResearchRunRecord,
    error: &DeepResearchError,
    now: TimestampMs,
) {
    let reason = error.to_string();
    run_record.state = DeepResearchRunState::Failed;
    run_record.stop_reason = Some(StopReason::FailedAttempts);
    run_record.failure_reason = Some(reason.clone());
    run_record.updated_at = now;
    run_record.ended_at = Some(now);
    let _ = store.update_run(run_record).await;
    let (tokens_spent, passages_retained) = match (
        current_budget(store, run_record).await,
        store.passages().await,
    ) {
        (Ok(budget), Ok(passages)) => (budget.tokens_spent, passages.len()),
        _ => (0, 0),
    };
    let summary = build_summary(
        run_record,
        Some("failed"),
        tokens_spent,
        passages_retained,
    );
    events.emit(SessionEvent::DeepResearchCompleted {
        deep_research: summary,
        notification: t!(
            crate::deep_research::strings::NOTIFICATION_FAILED,
            run_id = run_record.run_id.as_str(),
            reason = reason.as_str(),
            spent = tokens_spent.to_string(),
            budget = run_record.token_budget.to_string(),
            passages = passages_retained.to_string(),
            resume_id = run_record.run_id.as_str()
        )
        .to_string(),
    });
}

pub(in crate::deep_research) async fn build_completed_outcome(
    store: &DeepResearchStore,
    record: &DeepResearchRunRecord,
) -> Result<DeepResearchOutcome, DeepResearchError> {
    let budget = current_budget(store, record).await?;
    let passages = store.passages().await?;
    let verification = store
        .latest_verification()
        .await?
        .unwrap_or_else(|| VerificationReport {
            pass_number: 0,
            claims: Vec::new(),
            attribution_note: ATTRIBUTION_NOTE.to_owned(),
        });
    Ok(DeepResearchOutcome {
        run_id: record.run_id.clone(),
        depth: record.depth,
        state: record.state,
        stop_reason: record.stop_reason.unwrap_or(StopReason::AnsweredGaps),
        tokens_spent: budget.tokens_spent,
        token_budget: record.token_budget,
        tool_calls: budget.tool_calls,
        passages_retained: passages.len(),
        report_markdown: record.report_markdown.clone().unwrap_or_default(),
        verification,
    })
}
