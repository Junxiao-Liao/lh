use rust_i18n::t;
use std::{
    future::Future,
    path::Path,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::Poll,
};

use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::{
    provider::Provider,
    session_events::{EventSink, StopReason},
    store::TimestampMs,
};

use super::{
    budget::BudgetSnapshot,
    citation_judge::{VerifyReportRequest, verify_report},
    citation_types::{StructuredReport, VerificationReport},
    error::DeepResearchError,
    gather_state::{GatherBatchOutcome, GatherContext, execute_gather_actions},
    json_call::{JsonCallContext, complete_json_with_retry},
    prompt_build::{
        GatherRequestInput, SynthesizeRequestInput, build_gather_request, build_plan_request,
        build_reflect_request, build_repair_request, build_synthesize_request,
    },
    response_parse::{
        ReflectReply, parse_gather_reply, parse_plan_reply, parse_reflect_reply, parse_report_reply,
    },
    retention::load_retained_passages,
    runner::DeepResearchUsageRecorder,
    store::DeepResearchStore,
    telemetry::{current_budget, emit_event},
    types::{
        DeepResearchRunRecord, DepthProfile, GapRecord, GapStatus, PassageRecord, RetainedPassage,
        SourceRecord, StepRecord, StepState,
    },
};

pub(super) struct StageContext<'a> {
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

type ScoutFuture<'a> =
    Pin<Box<dyn Future<Output = Result<GatherBatchOutcome, DeepResearchError>> + Send + 'a>>;

pub(super) async fn ensure_initial_plan(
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
    let model_req = build_plan_request(
        stage.model,
        stage.thinking,
        &run_record.question,
        run_record.context_brief.as_deref(),
        profile,
        search_tools,
        fetch_tools,
    );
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

pub(super) async fn run_scout_batch(
    stage: &StageContext<'_>,
    gather_ctx: &GatherContext<'_>,
    run_record: &DeepResearchRunRecord,
    round: u32,
    gaps: &[GapRecord],
) -> Result<Vec<GatherBatchOutcome>, DeepResearchError> {
    if !run_record.parallel || gaps.len() <= 1 {
        let mut outcomes = Vec::with_capacity(gaps.len());
        for gap in gaps {
            let outcome = run_single_scout(stage, gather_ctx, run_record, round, gap).await?;
            let stop_early = outcome.interrupted || outcome.budget_capped;
            outcomes.push(outcome);
            if stop_early {
                break;
            }
        }
        return Ok(outcomes);
    }

    let semaphore = Arc::new(Semaphore::new(run_record.max_parallel_scouts.max(1)));
    let futures: Vec<ScoutFuture<'_>> = gaps
        .iter()
        .map(|gap| {
            let permit_pool = Arc::clone(&semaphore);
            let fut: ScoutFuture<'_> = Box::pin(async move {
                let _permit = tokio::select! {
                    biased;
                    _ = stage.cancel.cancelled() => return Err(DeepResearchError::Interrupted),
                    permit = permit_pool.acquire_owned() => permit.map_err(|_| {
                        DeepResearchError::ModelResponse {
                            stage: "gather".to_owned(),
                            detail: t!(crate::deep_research::strings::SEMAPHORE_CLOSED).to_string(),
                        }
                    })?,
                };
                run_single_scout(stage, gather_ctx, run_record, round, gap).await
            });
            fut
        })
        .collect();

    let results = join_all_pinned(futures, stage.cancel).await;
    let mut outcomes = Vec::with_capacity(results.len());
    for item in results {
        outcomes.push(item?);
    }
    Ok(outcomes)
}

async fn run_single_scout(
    stage: &StageContext<'_>,
    gather_ctx: &GatherContext<'_>,
    run_record: &DeepResearchRunRecord,
    round: u32,
    gap: &GapRecord,
) -> Result<GatherBatchOutcome, DeepResearchError> {
    if gather_ctx.interrupt.load(Ordering::Relaxed) || stage.cancel.is_cancelled() {
        return Ok(GatherBatchOutcome {
            interrupted: true,
            ..GatherBatchOutcome::default()
        });
    }
    let step_key = format!("round:{round}:gap:{}:plan", gap.gap_id);
    let gather_reply = if let Some(existing) = gather_ctx.store.step(&step_key).await?
        && existing.state == StepState::Completed
        && let Some(payload) = existing.result_payload.as_deref()
    {
        parse_gather_reply(payload)?
    } else {
        let budget = current_budget(gather_ctx.store, run_record).await?;
        if budget.exploration_exhausted() {
            return Ok(GatherBatchOutcome {
                budget_capped: true,
                ..GatherBatchOutcome::default()
            });
        }
        let known_sources: Vec<String> = gather_ctx
            .store
            .sources()
            .await?
            .into_iter()
            .map(|source| source.canonical_locator)
            .collect();
        let existing_passages = gather_ctx.store.passages().await?;
        let active_search = gather_ctx
            .shared
            .active_search_tools(gather_ctx.search_tools);
        let active_fetch = gather_ctx.shared.active_fetch_tools(gather_ctx.fetch_tools);
        let model_req = build_gather_request(GatherRequestInput {
            model: stage.model,
            thinking: stage.thinking,
            question: &run_record.question,
            gap,
            context_brief: run_record.context_brief.as_deref(),
            search_tools: &active_search,
            fetch_tools: &active_fetch,
            known_sources: &known_sources,
            existing_passages: &existing_passages,
            budget,
            max_fetches: run_record.max_fetches_per_round,
        });
        let call = complete_json_with_retry(
            &JsonCallContext {
                provider: stage.provider,
                events: stage.events,
                usage_recorder: stage.usage_recorder,
                interrupt: stage.interrupt,
                cancel: stage.cancel,
                now: gather_ctx.now,
            },
            model_req,
            parse_gather_reply,
        )
        .await?;
        gather_ctx
            .store
            .record_step(&StepRecord {
                step_key,
                phase: "gather".to_owned(),
                round_index: round,
                state: StepState::Completed,
                tokens_spent: call.tokens_spent,
                tokens_estimated: call.tokens_estimated,
                tool_calls: 0,
                result_payload: Some(call.raw_text),
                created_at: gather_ctx.now,
            })
            .await?;
        call.parsed
    };

    execute_gather_actions(gather_ctx, round, &gap.gap_id, &gather_reply).await
}

pub(super) async fn run_reflect_step(
    stage: &StageContext<'_>,
    run_record: &DeepResearchRunRecord,
    round: u32,
    budget: BudgetSnapshot,
) -> Result<ReflectReply, DeepResearchError> {
    let step_key = format!("round:{round}:reflect");
    if let Some(existing) = stage.store.step(&step_key).await?
        && existing.state == StepState::Completed
        && let Some(payload) = existing.result_payload.as_deref()
    {
        return parse_reflect_reply(payload);
    }
    let gaps = stage.store.gaps().await?;
    let passages = load_retained_passages(stage.workspace_root, stage.store).await?;
    let model_req = build_reflect_request(
        stage.model,
        stage.thinking,
        &run_record.question,
        round,
        &gaps,
        &passages,
        budget,
    );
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
        parse_reflect_reply,
    )
    .await?;
    stage
        .store
        .record_step(&StepRecord {
            step_key,
            phase: "reflect".to_owned(),
            round_index: round,
            state: StepState::Completed,
            tokens_spent: call.tokens_spent,
            tokens_estimated: call.tokens_estimated,
            tool_calls: 0,
            result_payload: Some(call.raw_text),
            created_at: stage.now,
        })
        .await?;
    Ok(call.parsed)
}

pub(super) async fn run_synthesize_step(
    stage: &StageContext<'_>,
    run_record: &DeepResearchRunRecord,
    profile: DepthProfile,
    passages: &[RetainedPassage],
    stop_reason: StopReason,
) -> Result<StructuredReport, DeepResearchError> {
    let step_key = "synth:draft";
    if let Some(existing) = stage.store.step(step_key).await?
        && existing.state == StepState::Completed
        && let Some(payload) = existing.result_payload.as_deref()
    {
        return parse_report_reply(payload, "synthesize");
    }
    let model_req = build_synthesize_request(SynthesizeRequestInput {
        model: stage.model,
        thinking: stage.thinking,
        question: &run_record.question,
        context_brief: run_record.context_brief.as_deref(),
        profile,
        outline: &run_record.outline,
        passages,
        stop_reason: stop_reason.as_str(),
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
        |raw| parse_report_reply(raw, "synthesize"),
    )
    .await?;
    stage
        .store
        .record_step(&StepRecord {
            step_key: step_key.to_owned(),
            phase: "synthesize".to_owned(),
            round_index: run_record.current_round,
            state: StepState::Completed,
            tokens_spent: call.tokens_spent,
            tokens_estimated: call.tokens_estimated,
            tool_calls: 0,
            result_payload: Some(call.raw_text),
            created_at: stage.now,
        })
        .await?;
    Ok(call.parsed)
}

pub(super) async fn run_verify_and_repair(
    stage: &StageContext<'_>,
    run_record: &DeepResearchRunRecord,
    mut report: StructuredReport,
    passages: &[RetainedPassage],
    passage_records: &[PassageRecord],
    sources: &[SourceRecord],
) -> Result<(StructuredReport, VerificationReport), DeepResearchError> {
    emit_event(stage.events, stage.store, run_record, Some("verify"), false).await?;

    let first_judge = verify_report(VerifyReportRequest {
        workspace_root: stage.workspace_root,
        store: stage.store,
        provider: stage.provider,
        model: stage.model,
        thinking: stage.thinking,
        pass_number: 1,
        structured: &report,
        passages: passage_records,
        sources,
        events: stage.events,
        usage_recorder: stage.usage_recorder,
        interrupt: stage.interrupt,
        cancel: stage.cancel,
        now: stage.now,
    })
    .await?;
    let mut verification = first_judge.report;

    if !verification.all_supported() {
        let budget = current_budget(stage.store, run_record).await?;
        if budget.reserve_available() && !stage.interrupt.load(Ordering::Relaxed) {
            emit_event(stage.events, stage.store, run_record, Some("repair"), false).await?;
            let repaired =
                run_repair_step(stage, run_record, &report, &verification, passages).await?;
            if let Some(repaired) = repaired {
                report = repaired;
                let second_judge = verify_report(VerifyReportRequest {
                    workspace_root: stage.workspace_root,
                    store: stage.store,
                    provider: stage.provider,
                    model: stage.model,
                    thinking: stage.thinking,
                    pass_number: 2,
                    structured: &report,
                    passages: passage_records,
                    sources,
                    events: stage.events,
                    usage_recorder: stage.usage_recorder,
                    interrupt: stage.interrupt,
                    cancel: stage.cancel,
                    now: stage.now,
                })
                .await?;
                verification = second_judge.report;
            }
        }
    }

    Ok((report, verification))
}

async fn run_repair_step(
    stage: &StageContext<'_>,
    run_record: &DeepResearchRunRecord,
    previous: &StructuredReport,
    verification: &VerificationReport,
    passages: &[RetainedPassage],
) -> Result<Option<StructuredReport>, DeepResearchError> {
    let step_key = "synth:repair:1";
    if let Some(existing) = stage.store.step(step_key).await?
        && existing.state == StepState::Completed
        && let Some(payload) = existing.result_payload.as_deref()
    {
        return Ok(Some(parse_report_reply(payload, "repair")?));
    }
    let rejected = verification.rejected_claims();
    if rejected.is_empty() {
        return Ok(None);
    }
    let model_req = build_repair_request(
        stage.model,
        stage.thinking,
        &run_record.question,
        previous,
        &rejected,
        passages,
    );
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
        |raw| parse_report_reply(raw, "repair"),
    )
    .await?;
    stage
        .store
        .record_step(&StepRecord {
            step_key: step_key.to_owned(),
            phase: "repair".to_owned(),
            round_index: run_record.current_round,
            state: StepState::Completed,
            tokens_spent: call.tokens_spent,
            tokens_estimated: call.tokens_estimated,
            tool_calls: 0,
            result_payload: Some(call.raw_text),
            created_at: stage.now,
        })
        .await?;
    Ok(Some(call.parsed))
}

async fn join_all_pinned(
    mut futures: Vec<ScoutFuture<'_>>,
    cancel: &CancellationToken,
) -> Vec<Result<GatherBatchOutcome, DeepResearchError>> {
    let mut outputs: Vec<Option<Result<GatherBatchOutcome, DeepResearchError>>> =
        (0..futures.len()).map(|_| None).collect();
    let collect = std::future::poll_fn(|cx| {
        let mut all_done = true;
        for (index, future) in futures.iter_mut().enumerate() {
            if outputs[index].is_some() {
                continue;
            }
            match future.as_mut().poll(cx) {
                Poll::Ready(value) => {
                    let interrupted = match &value {
                        Err(DeepResearchError::Interrupted) => true,
                        Ok(outcome) => outcome.interrupted,
                        Err(_) => false,
                    };
                    if interrupted {
                        cancel.cancel();
                        outputs[index] = Some(Err(DeepResearchError::Interrupted));
                        return Poll::Ready(());
                    }
                    outputs[index] = Some(value);
                }
                Poll::Pending => all_done = false,
            }
        }
        if all_done {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    });
    tokio::select! {
        biased;
        _ = cancel.cancelled() => return vec![Err(DeepResearchError::Interrupted)],
        () = collect => {}
    }
    outputs.into_iter().flatten().collect()
}
