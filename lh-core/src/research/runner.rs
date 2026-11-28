use std::{
    collections::HashMap,
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::Poll,
};

use tokio::sync::Semaphore;

use crate::{
    configuration::{ConfigurationKey, SharedConfiguration},
    entry_tree::EntryOrdinal,
    provider::{
        ModelMessage, ModelRequest, Provider, ProviderErrorKind, ProviderFactory, ThinkingKey,
        ThinkingValue, Usage,
    },
    session_events::{
        EventSink, RequestKind, ResearchRunState, ResearchSummary, SessionEvent, StopReason,
        ToolProgress,
    },
    store::TimestampMs,
    tools::{Approver, OutputRecorder, ToolRegistry, ToolRole},
};

use super::{
    budget::{BudgetSnapshot, charge_tokens},
    citation_check::ATTRIBUTION_NOTE,
    citation_judge::verify_report,
    citation_types::{StructuredReport, VerificationReport},
    database::{generate_run_id, open_existing_research_database, open_research_database},
    error::ResearchError,
    gatherer::{GatherBatchOutcome, GatherContext, SharedGatherState, execute_gather_actions},
    keys::{
        ResearchDefaultDepthKey, ResearchEffortKey, ResearchFetchToolsKey, ResearchModelKey,
        ResearchParallelKey, ResearchSearchToolsKey,
    },
    passage_io::read_passage_text,
    prompt_build::{
        build_gather_request, build_plan_request, build_reflect_request, build_repair_request,
        build_synthesize_request,
    },
    report_render::{ReportRenderContext, render_markdown},
    response_parse::{
        parse_gather_reply, parse_plan_reply, parse_reflect_reply, parse_report_reply,
    },
    store::ResearchStore,
    types::{
        DepthProfile, GapRecord, GapStatus, PassageRecord, ResearchLaunch, ResearchOutcome,
        ResearchRunRecord, RetainedPassage, StepRecord, StepState,
    },
};

const MAX_NEW_GAPS_PER_ROUND: usize = 2;
const MAX_JSON_RETRIES: usize = 2;

#[async_trait::async_trait]
pub trait ResearchUsageRecorder: Send + Sync {
    async fn record(&self, model: &str, usage: Option<Usage>, duration_ms: u64, now: TimestampMs);
}

pub struct ResearchRunRequest<'a> {
    pub workspace_root: PathBuf,
    pub launch: ResearchLaunch,
    pub provider: Arc<dyn Provider>,
    pub model: String,
    pub thinking: f64,
    pub provider_factory: Option<ProviderFactory>,
    pub configuration: SharedConfiguration,
    pub tools: Arc<ToolRegistry>,
    pub approver: Approver<'a>,
    pub call_entry: EntryOrdinal,
    pub output: &'a OutputRecorder,
    pub events: Arc<dyn EventSink>,
    pub usage_recorder: Option<Arc<dyn ResearchUsageRecorder>>,
    pub interrupt: Arc<AtomicBool>,
    pub now: TimestampMs,
}

pub(super) struct JsonCallResult<T> {
    pub parsed: T,
    pub raw_text: String,
    pub tokens_spent: u64,
    pub tokens_estimated: bool,
}

pub(super) async fn complete_json_with_retry<T, F>(
    provider: &dyn Provider,
    mut request: ModelRequest,
    events: &Arc<dyn EventSink>,
    usage_recorder: Option<&Arc<dyn ResearchUsageRecorder>>,
    interrupt: &Arc<AtomicBool>,
    now: TimestampMs,
    parse: F,
) -> Result<JsonCallResult<T>, ResearchError>
where
    F: Fn(&str) -> Result<T, ResearchError>,
{
    let mut total_tokens_spent = 0u64;
    let mut any_estimated = false;
    for attempt in 0..=MAX_JSON_RETRIES {
        if interrupt.load(Ordering::Relaxed) {
            return Err(ResearchError::Interrupted);
        }
        let started = std::time::Instant::now();
        let response = match provider
            .complete_cancellable(&request, Arc::clone(interrupt))
            .await
        {
            Ok(response) => response,
            Err(error) if error.kind == ProviderErrorKind::Cancelled => {
                return Err(ResearchError::Interrupted);
            }
            Err(error) => return Err(ResearchError::from(error)),
        };
        let duration_ms = started.elapsed().as_millis() as u64;
        emit_and_record_usage(
            events,
            usage_recorder,
            &request.model,
            response.usage,
            duration_ms,
            now,
        )
        .await;
        let raw_text = response.text.as_deref().unwrap_or_default().to_owned();
        let (tokens_spent, tokens_estimated) =
            charge_tokens(&request, response.text.as_deref(), response.usage);
        total_tokens_spent = total_tokens_spent.saturating_add(tokens_spent);
        any_estimated |= tokens_estimated;
        match parse(&raw_text) {
            Ok(parsed) => {
                return Ok(JsonCallResult {
                    parsed,
                    raw_text,
                    tokens_spent: total_tokens_spent,
                    tokens_estimated: any_estimated,
                });
            }
            Err(ResearchError::ModelResponse { stage, detail }) if attempt < MAX_JSON_RETRIES => {
                request.messages.push(ModelMessage::Assistant {
                    text: raw_text,
                });
                request.messages.push(ModelMessage::User {
                    text: format!(
                        "Your previous {stage} response was not valid JSON matching the required schema ({detail}). Reply with one valid JSON object only and no extra prose."
                    ),
                });
            }
            Err(error) => return Err(error),
        }
    }
    Err(ResearchError::ModelResponse {
        stage: "json_retry".to_owned(),
        detail: "exhausted JSON format retries".to_owned(),
    })
}

pub async fn run(request: ResearchRunRequest<'_>) -> Result<ResearchOutcome, ResearchError> {
    let config = request.configuration.get();
    let (provider, model) = resolve_provider_and_model(&request, &config)?;
    let thinking = ResearchEffortKey::resolve(&config)
        .map(ThinkingValue::as_f64)
        .unwrap_or_else(|| {
            if config.source(ThinkingKey::NAME).is_some() {
                ThinkingKey::resolve(&config).as_f64()
            } else {
                request.thinking
            }
        });
    let search_tools = request.launch.search_tools.clone().unwrap_or_else(|| {
        let configured = ResearchSearchToolsKey::resolve(&config);
        if configured.is_empty() {
            request.tools.tools_with_role(ToolRole::WebSearch)
        } else {
            configured
        }
    });
    let fetch_tools = request.launch.fetch_tools.clone().unwrap_or_else(|| {
        let configured = ResearchFetchToolsKey::resolve(&config);
        if configured.is_empty() {
            request.tools.tools_with_role(ToolRole::WebFetch)
        } else {
            configured
        }
    });

    let (database, mut run_record) = match &request.launch.resume {
        Some(run_id) => {
            let Some(db) =
                open_existing_research_database(&request.workspace_root, run_id).await?
            else {
                return Err(ResearchError::RunNotFound {
                    run_id: run_id.as_str().to_owned(),
                });
            };
            let store = ResearchStore::new(&db);
            let Some(mut existing) = store.run().await? else {
                return Err(ResearchError::RunNotFound {
                    run_id: run_id.as_str().to_owned(),
                });
            };
            if existing.state == ResearchRunState::Completed {
                return build_completed_outcome(&store, &existing).await;
            }
            existing.state = ResearchRunState::Running;
            existing.stop_reason = None;
            existing.updated_at = request.now;
            existing.ended_at = None;
            store.update_run(&existing).await?;
            (db, existing)
        }
        None => {
            let question = request
                .launch
                .question
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .ok_or_else(|| ResearchError::ModelResponse {
                    stage: "launch".to_owned(),
                    detail: "question must not be empty".to_owned(),
                })?
                .to_owned();
            let depth = request
                .launch
                .depth
                .unwrap_or_else(|| ResearchDefaultDepthKey::resolve(&config));
            let profile = DepthProfile::for_depth(depth);
            let parallel = request
                .launch
                .parallel
                .unwrap_or_else(|| ResearchParallelKey::resolve(&config));
            let token_budget = request.launch.token_budget.unwrap_or(profile.token_budget);
            let run_id = generate_run_id(request.now);
            let db = open_research_database(&request.workspace_root, &run_id).await?;
            let store = ResearchStore::new(&db);
            let record = ResearchRunRecord {
                run_id,
                question,
                depth,
                parent_session_id: request.launch.parent_session_id.clone(),
                context_brief: request.launch.context_brief.clone(),
                parallel,
                token_budget,
                reserve_percent: profile.reserve_percent,
                max_rounds: profile.max_rounds,
                max_parallel_scouts: profile.max_parallel_scouts,
                max_fetches_per_round: profile.max_fetches_per_round,
                max_tool_calls: profile.max_tool_calls,
                max_no_progress: profile.max_no_progress,
                max_failed_attempts: profile.max_failed_attempts,
                state: ResearchRunState::Running,
                stop_reason: None,
                current_round: 0,
                consecutive_no_progress: 0,
                consecutive_failures: 0,
                outline: Vec::new(),
                report_markdown: None,
                report_json: None,
                created_at: request.now,
                updated_at: request.now,
                ended_at: None,
            };
            store.create_run(&record).await?;
            (db, record)
        }
    };

    let store = ResearchStore::new(&database);
    let profile = DepthProfile {
        depth: run_record.depth,
        token_budget: run_record.token_budget,
        reserve_percent: run_record.reserve_percent,
        max_rounds: run_record.max_rounds,
        max_parallel_scouts: run_record.max_parallel_scouts,
        max_fetches_per_round: run_record.max_fetches_per_round,
        max_tool_calls: run_record.max_tool_calls,
        max_no_progress: run_record.max_no_progress,
        max_failed_attempts: run_record.max_failed_attempts,
        output_shape: DepthProfile::for_depth(run_record.depth).output_shape,
    };

    emit_event(&request.events, &store, &run_record, Some("plan"), true).await?;

    if request.interrupt.load(Ordering::Relaxed) {
        return finish_interrupted(&request.events, &store, &mut run_record, request.now).await;
    }

    match ensure_initial_plan(
        &store,
        &mut run_record,
        provider.as_ref(),
        &model,
        thinking,
        profile,
        &search_tools,
        &fetch_tools,
        &request.events,
        request.usage_recorder.as_ref(),
        &request.interrupt,
        request.now,
    )
    .await
    {
        Ok(()) => {}
        Err(ResearchError::Interrupted) => {
            return finish_interrupted(&request.events, &store, &mut run_record, request.now).await;
        }
        Err(error) => return Err(error),
    }

    let initial_budget = current_budget(&store, &run_record).await?;
    let shared_gather = SharedGatherState::new(
        initial_budget.tool_calls,
        run_record.max_tool_calls,
        run_record.max_fetches_per_round,
    );

    let stop_reason = loop {
        if request.interrupt.load(Ordering::Relaxed) {
            return finish_interrupted(&request.events, &store, &mut run_record, request.now).await;
        }
        let gaps = store.gaps().await?;
        let open_gaps: Vec<GapRecord> = gaps
            .iter()
            .filter(|gap| gap.status == GapStatus::Open)
            .cloned()
            .collect();
        if open_gaps.is_empty() {
            let any_unanswerable = gaps.iter().any(|gap| gap.status == GapStatus::Unanswerable);
            let any_answered = gaps.iter().any(|gap| gap.status == GapStatus::Answered);
            if any_unanswerable && !any_answered {
                break StopReason::Unanswerable;
            }
            break StopReason::AnsweredGaps;
        }
        let budget = current_budget(&store, &run_record).await?;
        if budget.exploration_exhausted() || run_record.current_round >= run_record.max_rounds {
            break StopReason::BudgetExhausted;
        }
        if run_record.consecutive_failures >= run_record.max_failed_attempts {
            break StopReason::FailedAttempts;
        }
        if run_record.consecutive_no_progress >= run_record.max_no_progress {
            break StopReason::DiminishingReturns;
        }

        let round = run_record.current_round + 1;
        shared_gather.reset_round_fetches();
        emit_event(
            &request.events,
            &store,
            &run_record,
            Some(&format!("round {round}: gather")),
            false,
        )
        .await?;

        let scout_count = if run_record.parallel {
            run_record.max_parallel_scouts.min(open_gaps.len()).max(1)
        } else {
            1
        };
        let batch_gaps: Vec<GapRecord> = open_gaps.into_iter().take(scout_count).collect();
        let gather_ctx = GatherContext {
            workspace_root: &request.workspace_root,
            run_id: &run_record.run_id,
            store: &store,
            tools: request.tools.as_ref(),
            approver: request.approver,
            output: request.output,
            progress: ToolProgress::new(
                Arc::clone(&request.events),
                format!("research-{}", run_record.run_id.as_str()),
            ),
            call_entry: request.call_entry,
            interrupt: request.interrupt.as_ref(),
            search_tools: &search_tools,
            fetch_tools: &fetch_tools,
            shared: &shared_gather,
            now: request.now,
        };

        let outcomes = match run_scout_batch(
            &gather_ctx,
            &run_record,
            provider.as_ref(),
            &model,
            thinking,
            &request.events,
            request.usage_recorder.as_ref(),
            &request.interrupt,
            round,
            &batch_gaps,
        )
        .await
        {
            Ok(outcomes) => outcomes,
            Err(ResearchError::Interrupted) => {
                return finish_interrupted(&request.events, &store, &mut run_record, request.now)
                    .await;
            }
            Err(error) => return Err(error),
        };

        let mut round_new_passages = 0usize;
        let mut round_succeeded = 0usize;
        let mut round_failed = 0usize;
        let mut round_interrupted = false;
        let mut round_budget_capped = false;
        for outcome in outcomes {
            round_new_passages += outcome.new_passages;
            round_succeeded += outcome.succeeded_actions;
            round_failed += outcome.failed_actions;
            round_interrupted |= outcome.interrupted;
            round_budget_capped |= outcome.budget_capped;
        }

        if round_interrupted || request.interrupt.load(Ordering::Relaxed) {
            return finish_interrupted(&request.events, &store, &mut run_record, request.now).await;
        }

        if round_budget_capped {
            run_record.current_round = round;
            run_record.updated_at = request.now;
            store.update_run(&run_record).await?;
            break StopReason::BudgetExhausted;
        }

        let after_gather_budget = current_budget(&store, &run_record).await?;
        if after_gather_budget.exploration_exhausted() {
            run_record.current_round = round;
            run_record.updated_at = request.now;
            store.update_run(&run_record).await?;
            break StopReason::BudgetExhausted;
        }

        emit_event(
            &request.events,
            &store,
            &run_record,
            Some(&format!("round {round}: reflect")),
            false,
        )
        .await?;

        let reflect_result = match run_reflect_step(
            &request.workspace_root,
            &store,
            &run_record,
            provider.as_ref(),
            &model,
            thinking,
            &request.events,
            request.usage_recorder.as_ref(),
            &request.interrupt,
            round,
            after_gather_budget,
            request.now,
        )
        .await
        {
            Ok(result) => result,
            Err(ResearchError::Interrupted) => {
                return finish_interrupted(&request.events, &store, &mut run_record, request.now)
                    .await;
            }
            Err(error) => return Err(error),
        };

        if request.interrupt.load(Ordering::Relaxed) {
            return finish_interrupted(&request.events, &store, &mut run_record, request.now).await;
        }

        let mut resolved_this_round = 0usize;
        let mut gaps_by_id: HashMap<String, GapRecord> = store
            .gaps()
            .await?
            .into_iter()
            .map(|gap| (gap.gap_id.clone(), gap))
            .collect();

        for answered_id in &reflect_result.answered_gap_ids {
            if let Some(gap) = gaps_by_id.get_mut(answered_id)
                && gap.status == GapStatus::Open
            {
                gap.status = GapStatus::Answered;
                gap.updated_round = round;
                if let Some(note) = reflect_result.gap_notes.get(answered_id) {
                    gap.evidence_summary = Some(note.clone());
                }
                store.upsert_gap(gap).await?;
                resolved_this_round += 1;
            }
        }
        for (gap_id, note) in &reflect_result.gap_notes {
            if let Some(gap) = gaps_by_id.get_mut(gap_id)
                && gap.evidence_summary.as_deref() != Some(note.as_str())
            {
                gap.evidence_summary = Some(note.clone());
                gap.updated_round = round;
                store.upsert_gap(gap).await?;
            }
        }
        if reflect_result.unanswerable {
            for gap in gaps_by_id.values_mut() {
                if gap.status == GapStatus::Open {
                    gap.status = GapStatus::Unanswerable;
                    gap.updated_round = round;
                    store.upsert_gap(gap).await?;
                }
            }
            run_record.current_round = round;
            run_record.updated_at = request.now;
            store.update_run(&run_record).await?;
            break StopReason::Unanswerable;
        }
        for new_gap in reflect_result.new_gaps.iter().take(MAX_NEW_GAPS_PER_ROUND) {
            if !new_gap.id.trim().is_empty()
                && !new_gap.description.trim().is_empty()
                && !gaps_by_id.contains_key(&new_gap.id)
            {
                let record = GapRecord {
                    gap_id: new_gap.id.clone(),
                    description: new_gap.description.clone(),
                    priority: new_gap.priority,
                    status: GapStatus::Open,
                    evidence_summary: None,
                    created_round: round,
                    updated_round: round,
                };
                store.upsert_gap(&record).await?;
                gaps_by_id.insert(record.gap_id.clone(), record);
            }
        }

        if round_failed > 0 && round_succeeded == 0 && round_new_passages == 0 {
            run_record.consecutive_failures += 1;
        } else {
            run_record.consecutive_failures = 0;
        }
        if round_new_passages == 0 && resolved_this_round == 0 {
            run_record.consecutive_no_progress += 1;
        } else {
            run_record.consecutive_no_progress = 0;
        }
        run_record.current_round = round;
        run_record.updated_at = request.now;
        store.update_run(&run_record).await?;
    };

    if request.interrupt.load(Ordering::Relaxed) {
        return finish_interrupted(&request.events, &store, &mut run_record, request.now).await;
    }

    emit_event(
        &request.events,
        &store,
        &run_record,
        Some("synthesize"),
        false,
    )
    .await?;

    let passages = load_retained_passages(&request.workspace_root, &store).await?;
    let passage_records: Vec<PassageRecord> =
        passages.iter().map(|entry| entry.record.clone()).collect();
    let sources = store.sources().await?;

    let mut report = match run_synthesize_step(
        &store,
        &run_record,
        provider.as_ref(),
        &model,
        thinking,
        profile,
        &passages,
        stop_reason,
        &request.events,
        request.usage_recorder.as_ref(),
        &request.interrupt,
        request.now,
    )
    .await
    {
        Ok(report) => report,
        Err(ResearchError::Interrupted) => {
            return finish_interrupted(&request.events, &store, &mut run_record, request.now).await;
        }
        Err(error) => return Err(error),
    };

    if request.interrupt.load(Ordering::Relaxed) {
        return finish_interrupted(&request.events, &store, &mut run_record, request.now).await;
    }

    emit_event(&request.events, &store, &run_record, Some("verify"), false).await?;

    let first_judge = match verify_report(
        &request.workspace_root,
        &store,
        provider.as_ref(),
        &model,
        thinking,
        1,
        &report,
        &passage_records,
        &sources,
        &request.events,
        request.usage_recorder.as_ref(),
        &request.interrupt,
        request.now,
    )
    .await
    {
        Ok(outcome) => outcome,
        Err(ResearchError::Interrupted) => {
            return finish_interrupted(&request.events, &store, &mut run_record, request.now).await;
        }
        Err(error) => return Err(error),
    };
    let mut verification = first_judge.report;

    if !verification.all_supported() {
        let budget = current_budget(&store, &run_record).await?;
        if budget.reserve_available() && !request.interrupt.load(Ordering::Relaxed) {
            emit_event(&request.events, &store, &run_record, Some("repair"), false).await?;
            let repaired = match run_repair_step(
                &store,
                &run_record,
                provider.as_ref(),
                &model,
                thinking,
                &report,
                &verification,
                &passages,
                &request.events,
                request.usage_recorder.as_ref(),
                &request.interrupt,
                request.now,
            )
            .await
            {
                Ok(repaired) => repaired,
                Err(ResearchError::Interrupted) => {
                    return finish_interrupted(
                        &request.events,
                        &store,
                        &mut run_record,
                        request.now,
                    )
                    .await;
                }
                Err(error) => return Err(error),
            };
            if let Some(repaired) = repaired {
                report = repaired;
                let second_judge = match verify_report(
                    &request.workspace_root,
                    &store,
                    provider.as_ref(),
                    &model,
                    thinking,
                    2,
                    &report,
                    &passage_records,
                    &sources,
                    &request.events,
                    request.usage_recorder.as_ref(),
                    &request.interrupt,
                    request.now,
                )
                .await
                {
                    Ok(outcome) => outcome,
                    Err(ResearchError::Interrupted) => {
                        return finish_interrupted(
                            &request.events,
                            &store,
                            &mut run_record,
                            request.now,
                        )
                        .await;
                    }
                    Err(error) => return Err(error),
                };
                verification = second_judge.report;
            }
        }
    }

    let final_budget = current_budget(&store, &run_record).await?;
    let passage_map: HashMap<String, PassageRecord> = passage_records
        .iter()
        .cloned()
        .map(|record| (record.passage_id.as_str().to_owned(), record))
        .collect();
    let markdown = render_markdown(&ReportRenderContext {
        run_id: &run_record.run_id,
        question: &run_record.question,
        depth: run_record.depth,
        stop_reason,
        tokens_spent: final_budget.tokens_spent,
        token_budget: run_record.token_budget,
        report: &report,
        verification: &verification,
        passages: &passage_map,
    });

    run_record.state = ResearchRunState::Completed;
    run_record.stop_reason = Some(stop_reason);
    run_record.report_markdown = Some(markdown.clone());
    run_record.report_json = serde_json::to_string(&report).ok();
    run_record.updated_at = request.now;
    run_record.ended_at = Some(request.now);
    store.update_run(&run_record).await?;

    let summary = build_summary(
        &run_record,
        Some("completed"),
        final_budget.tokens_spent,
        passage_records.len(),
    );
    request.events.emit(SessionEvent::ResearchCompleted {
        research: summary,
        notification: format!(
            "Research {} completed ({}, {}/{} tokens, {} passages).",
            run_record.run_id.as_str(),
            stop_reason.as_str(),
            final_budget.tokens_spent,
            run_record.token_budget,
            passage_records.len()
        ),
    });

    Ok(ResearchOutcome {
        run_id: run_record.run_id,
        depth: run_record.depth,
        state: ResearchRunState::Completed,
        stop_reason,
        tokens_spent: final_budget.tokens_spent,
        token_budget: run_record.token_budget,
        tool_calls: final_budget.tool_calls,
        passages_retained: passage_records.len(),
        report_markdown: markdown,
        verification,
    })
}

type ScoutFuture<'a> =
    Pin<Box<dyn Future<Output = Result<GatherBatchOutcome, ResearchError>> + Send + 'a>>;

#[allow(clippy::too_many_arguments)]
async fn run_scout_batch(
    gather_ctx: &GatherContext<'_>,
    run_record: &ResearchRunRecord,
    provider: &dyn Provider,
    model: &str,
    thinking: f64,
    events: &Arc<dyn EventSink>,
    usage_recorder: Option<&Arc<dyn ResearchUsageRecorder>>,
    interrupt: &Arc<AtomicBool>,
    round: u32,
    gaps: &[GapRecord],
) -> Result<Vec<GatherBatchOutcome>, ResearchError> {
    if !run_record.parallel || gaps.len() <= 1 {
        let mut outcomes = Vec::with_capacity(gaps.len());
        for gap in gaps {
            let outcome = run_single_scout(
                gather_ctx,
                run_record,
                provider,
                model,
                thinking,
                events,
                usage_recorder,
                interrupt,
                round,
                gap,
            )
            .await?;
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
                let _permit = permit_pool.acquire_owned().await.map_err(|_| {
                    ResearchError::ModelResponse {
                        stage: "gather".to_owned(),
                        detail: "scout concurrency semaphore closed".to_owned(),
                    }
                })?;
                run_single_scout(
                    gather_ctx,
                    run_record,
                    provider,
                    model,
                    thinking,
                    events,
                    usage_recorder,
                    interrupt,
                    round,
                    gap,
                )
                .await
            });
            fut
        })
        .collect();

    let results = join_all_pinned(futures).await;
    let mut outcomes = Vec::with_capacity(results.len());
    for item in results {
        outcomes.push(item?);
    }
    Ok(outcomes)
}

#[allow(clippy::too_many_arguments)]
async fn run_single_scout(
    gather_ctx: &GatherContext<'_>,
    run_record: &ResearchRunRecord,
    provider: &dyn Provider,
    model: &str,
    thinking: f64,
    events: &Arc<dyn EventSink>,
    usage_recorder: Option<&Arc<dyn ResearchUsageRecorder>>,
    interrupt: &Arc<AtomicBool>,
    round: u32,
    gap: &GapRecord,
) -> Result<GatherBatchOutcome, ResearchError> {
    if gather_ctx.interrupt.load(Ordering::Relaxed) {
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
        let model_req = build_gather_request(
            model,
            thinking,
            &run_record.question,
            gap,
            run_record.context_brief.as_deref(),
            &active_search,
            &active_fetch,
            &known_sources,
            &existing_passages,
            budget,
            run_record.max_fetches_per_round,
        );
        let call = complete_json_with_retry(
            provider,
            model_req,
            events,
            usage_recorder,
            interrupt,
            gather_ctx.now,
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

#[allow(clippy::too_many_arguments)]
async fn ensure_initial_plan(
    store: &ResearchStore,
    run_record: &mut ResearchRunRecord,
    provider: &dyn Provider,
    model: &str,
    thinking: f64,
    profile: DepthProfile,
    search_tools: &[String],
    fetch_tools: &[String],
    events: &Arc<dyn EventSink>,
    usage_recorder: Option<&Arc<dyn ResearchUsageRecorder>>,
    interrupt: &Arc<AtomicBool>,
    now: TimestampMs,
) -> Result<(), ResearchError> {
    let step_key = "plan:init";
    if let Some(existing) = store.step(step_key).await?
        && existing.state == StepState::Completed
    {
        return Ok(());
    }
    let model_req = build_plan_request(
        model,
        thinking,
        &run_record.question,
        run_record.context_brief.as_deref(),
        profile,
        search_tools,
        fetch_tools,
    );
    let call = complete_json_with_retry(
        provider,
        model_req,
        events,
        usage_recorder,
        interrupt,
        now,
        parse_plan_reply,
    )
    .await?;
    let plan = call.parsed;
    run_record.outline = plan.outline;
    run_record.updated_at = now;
    store.update_run(run_record).await?;
    for gap in plan.gaps {
        store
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
    store
        .record_step(&StepRecord {
            step_key: step_key.to_owned(),
            phase: "plan".to_owned(),
            round_index: 0,
            state: StepState::Completed,
            tokens_spent: call.tokens_spent,
            tokens_estimated: call.tokens_estimated,
            tool_calls: 0,
            result_payload: Some(call.raw_text),
            created_at: now,
        })
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn run_reflect_step(
    workspace_root: &std::path::Path,
    store: &ResearchStore,
    run_record: &ResearchRunRecord,
    provider: &dyn Provider,
    model: &str,
    thinking: f64,
    events: &Arc<dyn EventSink>,
    usage_recorder: Option<&Arc<dyn ResearchUsageRecorder>>,
    interrupt: &Arc<AtomicBool>,
    round: u32,
    budget: BudgetSnapshot,
    now: TimestampMs,
) -> Result<super::response_parse::ReflectReply, ResearchError> {
    let step_key = format!("round:{round}:reflect");
    if let Some(existing) = store.step(&step_key).await?
        && existing.state == StepState::Completed
        && let Some(payload) = existing.result_payload.as_deref()
    {
        return parse_reflect_reply(payload);
    }
    let gaps = store.gaps().await?;
    let passages = load_retained_passages(workspace_root, store).await?;
    let model_req = build_reflect_request(
        model,
        thinking,
        &run_record.question,
        round,
        &gaps,
        &passages,
        budget,
    );
    let call = complete_json_with_retry(
        provider,
        model_req,
        events,
        usage_recorder,
        interrupt,
        now,
        parse_reflect_reply,
    )
    .await?;
    store
        .record_step(&StepRecord {
            step_key,
            phase: "reflect".to_owned(),
            round_index: round,
            state: StepState::Completed,
            tokens_spent: call.tokens_spent,
            tokens_estimated: call.tokens_estimated,
            tool_calls: 0,
            result_payload: Some(call.raw_text),
            created_at: now,
        })
        .await?;
    Ok(call.parsed)
}

#[allow(clippy::too_many_arguments)]
async fn run_synthesize_step(
    store: &ResearchStore,
    run_record: &ResearchRunRecord,
    provider: &dyn Provider,
    model: &str,
    thinking: f64,
    profile: DepthProfile,
    passages: &[RetainedPassage],
    stop_reason: StopReason,
    events: &Arc<dyn EventSink>,
    usage_recorder: Option<&Arc<dyn ResearchUsageRecorder>>,
    interrupt: &Arc<AtomicBool>,
    now: TimestampMs,
) -> Result<StructuredReport, ResearchError> {
    let step_key = "synth:draft";
    if let Some(existing) = store.step(step_key).await?
        && existing.state == StepState::Completed
        && let Some(payload) = existing.result_payload.as_deref()
    {
        return parse_report_reply(payload, "synthesize");
    }
    let model_req = build_synthesize_request(
        model,
        thinking,
        &run_record.question,
        run_record.context_brief.as_deref(),
        profile,
        &run_record.outline,
        passages,
        stop_reason.as_str(),
    );
    let call = complete_json_with_retry(
        provider,
        model_req,
        events,
        usage_recorder,
        interrupt,
        now,
        |raw| parse_report_reply(raw, "synthesize"),
    )
    .await?;
    store
        .record_step(&StepRecord {
            step_key: step_key.to_owned(),
            phase: "synthesize".to_owned(),
            round_index: run_record.current_round,
            state: StepState::Completed,
            tokens_spent: call.tokens_spent,
            tokens_estimated: call.tokens_estimated,
            tool_calls: 0,
            result_payload: Some(call.raw_text),
            created_at: now,
        })
        .await?;
    Ok(call.parsed)
}

#[allow(clippy::too_many_arguments)]
async fn run_repair_step(
    store: &ResearchStore,
    run_record: &ResearchRunRecord,
    provider: &dyn Provider,
    model: &str,
    thinking: f64,
    previous: &StructuredReport,
    verification: &VerificationReport,
    passages: &[RetainedPassage],
    events: &Arc<dyn EventSink>,
    usage_recorder: Option<&Arc<dyn ResearchUsageRecorder>>,
    interrupt: &Arc<AtomicBool>,
    now: TimestampMs,
) -> Result<Option<StructuredReport>, ResearchError> {
    let step_key = "synth:repair:1";
    if let Some(existing) = store.step(step_key).await?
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
        model,
        thinking,
        &run_record.question,
        previous,
        &rejected,
        passages,
    );
    let call = complete_json_with_retry(
        provider,
        model_req,
        events,
        usage_recorder,
        interrupt,
        now,
        |raw| parse_report_reply(raw, "repair"),
    )
    .await?;
    store
        .record_step(&StepRecord {
            step_key: step_key.to_owned(),
            phase: "repair".to_owned(),
            round_index: run_record.current_round,
            state: StepState::Completed,
            tokens_spent: call.tokens_spent,
            tokens_estimated: call.tokens_estimated,
            tool_calls: 0,
            result_payload: Some(call.raw_text),
            created_at: now,
        })
        .await?;
    Ok(Some(call.parsed))
}

async fn finish_interrupted(
    events: &Arc<dyn EventSink>,
    store: &ResearchStore,
    run_record: &mut ResearchRunRecord,
    now: TimestampMs,
) -> Result<ResearchOutcome, ResearchError> {
    run_record.state = ResearchRunState::Interrupted;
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
    events.emit(SessionEvent::ResearchCompleted {
        research: summary,
        notification: format!(
            "Research {} interrupted ({}/{} tokens, {} passages retained). Resume with run_id {}.",
            run_record.run_id.as_str(),
            budget.tokens_spent,
            run_record.token_budget,
            passages.len(),
            run_record.run_id.as_str()
        ),
    });
    Ok(ResearchOutcome {
        run_id: run_record.run_id.clone(),
        depth: run_record.depth,
        state: ResearchRunState::Interrupted,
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

async fn build_completed_outcome(
    store: &ResearchStore,
    record: &ResearchRunRecord,
) -> Result<ResearchOutcome, ResearchError> {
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
    Ok(ResearchOutcome {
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

async fn current_budget(
    store: &ResearchStore,
    run_record: &ResearchRunRecord,
) -> Result<BudgetSnapshot, ResearchError> {
    let steps = store.steps().await?;
    Ok(BudgetSnapshot::from_steps(
        run_record.token_budget,
        run_record.reserve_percent,
        run_record.max_tool_calls,
        &steps,
    ))
}

async fn load_retained_passages(
    workspace_root: &std::path::Path,
    store: &ResearchStore,
) -> Result<Vec<RetainedPassage>, ResearchError> {
    let records = store.passages().await?;
    let mut retained = Vec::with_capacity(records.len());
    for record in records {
        if let Ok(text) = read_passage_text(workspace_root, &record) {
            retained.push(RetainedPassage { record, text });
        }
    }
    Ok(retained)
}

fn resolve_provider_and_model(
    request: &ResearchRunRequest<'_>,
    config: &crate::configuration::Configuration,
) -> Result<(Arc<dyn Provider>, String), ResearchError> {
    if let Some(reference) = ResearchModelKey::resolve(config)
        && let Some(factory) = &request.provider_factory
    {
        let resolved = factory
            .resolve(&reference)
            .map_err(|error| ResearchError::ModelResolution {
                detail: error.to_string(),
            })?;
        return Ok((resolved.provider, reference.as_str().to_owned()));
    }
    Ok((Arc::clone(&request.provider), request.model.clone()))
}

async fn emit_and_record_usage(
    events: &Arc<dyn EventSink>,
    usage_recorder: Option<&Arc<dyn ResearchUsageRecorder>>,
    model: &str,
    usage: Option<Usage>,
    duration_ms: u64,
    now: TimestampMs,
) {
    if let Some(recorder) = usage_recorder {
        recorder.record(model, usage, duration_ms, now).await;
    }
    events.emit(SessionEvent::RequestCompleted {
        kind: RequestKind::Research,
        usage,
        duration_ms,
    });
}

async fn emit_event(
    events: &Arc<dyn EventSink>,
    store: &ResearchStore,
    run_record: &ResearchRunRecord,
    phase: Option<&str>,
    started: bool,
) -> Result<(), ResearchError> {
    let budget = current_budget(store, run_record).await?;
    let passages = store.passages().await?;
    let summary = build_summary(run_record, phase, budget.tokens_spent, passages.len());
    if started {
        events.emit(SessionEvent::ResearchStarted { research: summary });
    } else {
        events.emit(SessionEvent::ResearchUpdated { research: summary });
    }
    Ok(())
}

fn build_summary(
    run_record: &ResearchRunRecord,
    phase: Option<&str>,
    tokens_spent: u64,
    passages_retained: usize,
) -> ResearchSummary {
    ResearchSummary {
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

async fn join_all_pinned<T>(
    mut futures: Vec<Pin<Box<dyn Future<Output = T> + Send + '_>>>,
) -> Vec<T> {
    let mut outputs: Vec<Option<T>> = (0..futures.len()).map(|_| None).collect();
    std::future::poll_fn(|cx| {
        let mut all_done = true;
        for (index, future) in futures.iter_mut().enumerate() {
            if outputs[index].is_some() {
                continue;
            }
            match future.as_mut().poll(cx) {
                Poll::Ready(value) => outputs[index] = Some(value),
                Poll::Pending => all_done = false,
            }
        }
        if all_done {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    outputs.into_iter().flatten().collect()
}
