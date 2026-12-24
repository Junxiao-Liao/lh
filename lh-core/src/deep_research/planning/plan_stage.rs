use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

use tokio_util::sync::CancellationToken;

use crate::{
    deep_research::{
        error::DeepResearchError,
        json_call::{JsonCallContext, complete_json_with_retry},
        prompt_build::{PlanRequestInput, build_plan_request},
        response_parse::parse_plan_reply,
        runner::DeepResearchUsageRecorder,
        store::DeepResearchStore,
        types::{DeepResearchRunRecord, DepthProfile, GapRecord, GapStatus, StepRecord, StepState},
    },
    provider::Provider,
    session_events::EventSink,
    store::TimestampMs,
};

pub(in crate::deep_research) struct StageContext<'a> {
    pub workspace_root: &'a Path,
    pub store: &'a DeepResearchStore,
    pub provider: &'a dyn Provider,
    pub model: &'a str,
    pub thinking: f64,
    pub events: &'a Arc<dyn EventSink>,
    pub usage_recorder: Option<&'a Arc<dyn DeepResearchUsageRecorder>>,
    pub interrupt: &'a Arc<AtomicBool>,
    pub cancel: &'a CancellationToken,
    pub now: TimestampMs,
}

pub(in crate::deep_research) async fn ensure_initial_plan(
    stage: &StageContext<'_>,
    run_record: &mut DeepResearchRunRecord,
    profile: DepthProfile,
    search_tools: &[String],
    fetch_tools: &[String],
) -> Result<(), DeepResearchError> {
    let step_key = "plan:init";
    if let Some(existing) = stage.store.step(step_key).await?
        && existing.state == StepState::Completed
    {
        return Ok(());
    }
    let model_req = build_plan_request(&PlanRequestInput {
        model: stage.model,
        thinking: stage.thinking,
        question: &run_record.question,
        context_brief: run_record.context_brief.as_deref(),
        profile,
        search_tools,
        fetch_tools,
    });
    let call = complete_json_with_retry(
        &JsonCallContext {
            provider: stage.provider,
            events: stage.events,
            usage_recorder: stage.usage_recorder,
            interrupt: stage.interrupt,
            cancel: stage.cancel,
            now: stage.now,
        },
        model_req,
        parse_plan_reply,
    )
    .await?;
    let plan = call.parsed;
    run_record.outline = plan.outline;
    run_record.updated_at = stage.now;
    stage.store.update_run(run_record).await?;
    for gap in plan.gaps {
        stage
            .store
            .upsert_gap(&GapRecord {
                gap_id: gap.id,
                description: gap.description,
                priority: gap.priority,
                status: GapStatus::Open,
                evidence_summary: None,
                created_round: 0,
                updated_round: 0,
            })
            .await?;
    }
    stage
        .store
        .record_step(&StepRecord {
            step_key: step_key.to_owned(),
            phase: "plan".to_owned(),
            round_index: 0,
            state: StepState::Completed,
            tokens_spent: call.tokens_spent,
            tokens_estimated: call.tokens_estimated,
            tool_calls: 0,
            result_payload: Some(call.raw_text),
            created_at: stage.now,
        })
        .await?;
    Ok(())
}
