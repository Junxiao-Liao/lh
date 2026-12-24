use rust_i18n::t;
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, atomic::Ordering},
    task::Poll,
};

use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::deep_research::{
    budget::BudgetSnapshot,
    error::DeepResearchError,
    gather_state::{GatherBatchOutcome, GatherContext, execute_gather_actions},
    json_call::{JsonCallContext, complete_json_with_retry},
    planning::plan_stage::StageContext,
    prompt_build::{
        GatherRequestInput, ReflectRequestInput, build_gather_request, build_reflect_request,
    },
    response_parse::{ReflectReply, parse_gather_reply, parse_reflect_reply},
    retention::load_retained_passages,
    telemetry::current_budget,
    types::{DeepResearchRunRecord, GapRecord, StepRecord, StepState},
};

type ScoutFuture<'a> =
    Pin<Box<dyn Future<Output = Result<GatherBatchOutcome, DeepResearchError>> + Send + 'a>>;

pub(in crate::deep_research) async fn run_scout_batch(
    stage: &StageContext<'_>,
    gather_ctx: &GatherContext<'_>,
    run_record: &DeepResearchRunRecord,
    round: u32,
    gaps: &[GapRecord],
) -> Result<Vec<GatherBatchOutcome>, DeepResearchError> {
    if !run_record.parallel || gaps.len() <= 1 {
        let mut outcomes = Vec::with_capacity(gaps.len());
        for gap in gaps {
            let outcome =
                Box::pin(run_single_scout(stage, gather_ctx, run_record, round, gap)).await?;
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
                Box::pin(run_single_scout(stage, gather_ctx, run_record, round, gap)).await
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
        let model_req = build_gather_request(&GatherRequestInput {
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

    Box::pin(execute_gather_actions(
        gather_ctx,
        round,
        &gap.gap_id,
        &gather_reply,
    ))
    .await
}

pub(in crate::deep_research) async fn run_reflect_step(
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
    let model_req = build_reflect_request(&ReflectRequestInput {
        model: stage.model,
        thinking: stage.thinking,
        question: &run_record.question,
        round,
        gaps: &gaps,
        passages: &passages,
        budget,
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

async fn join_all_pinned(
    mut futures: Vec<ScoutFuture<'_>>,
    cancel: &CancellationToken,
) -> Vec<Result<GatherBatchOutcome, DeepResearchError>> {
    let mut outputs: Vec<Option<Result<GatherBatchOutcome, DeepResearchError>>> =
        (0..futures.len()).map(|_| None).collect();
    let collect = std::future::poll_fn(|cx| {
        let mut all_done = true;
        for (future, slot) in futures.iter_mut().zip(outputs.iter_mut()) {
            if slot.is_some() {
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
                        *slot = Some(Err(DeepResearchError::Interrupted));
                        return Poll::Ready(());
                    }
                    *slot = Some(value);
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
