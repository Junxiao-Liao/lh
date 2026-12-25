use rust_i18n::t;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use tokio_util::sync::CancellationToken;

use crate::{
    configuration::SharedConfiguration,
    entry_tree::EntryOrdinal,
    project_state::project_state_paths,
    provider::{Provider, ProviderFactory, Usage},
    session_events::{DeepResearchRunState, EventSink, SessionEvent},
    store::TimestampMs,
    tools::{Approver, OutputRecorder, ToolRegistry},
};

use crate::deep_research::{
    error::DeepResearchError,
    launch::{BootstrappedRun, LaunchResolution, bootstrap_run},
    loop_driver::{ExplorationTools, run_exploration_loop},
    report_render::{ReportRenderContext, render_markdown},
    retention::load_retained_passages,
    stages::{StageContext, ensure_initial_plan, run_synthesize_step, run_verify_and_repair},
    store::DeepResearchStore,
    telemetry::{build_summary, current_budget, emit_event, finish_failed, finish_interrupted},
    types::{
        DeepResearchLaunch, DeepResearchOutcome, DeepResearchRunRecord, DepthProfile, PassageRecord,
    },
};

#[async_trait::async_trait]
pub trait DeepResearchUsageRecorder: Send + Sync {
    async fn record(&self, model: &str, usage: Option<Usage>, duration_ms: u64, now: TimestampMs);
}

pub(crate) struct DeepResearchRunRequest<'a> {
    pub workspace_root: PathBuf,
    pub launch: DeepResearchLaunch,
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
    pub usage_recorder: Option<Arc<dyn DeepResearchUsageRecorder>>,
    pub interrupt: Arc<AtomicBool>,
    pub cancel: CancellationToken,
    pub now: TimestampMs,
}

pub(crate) async fn run(
    request: DeepResearchRunRequest<'_>,
) -> Result<DeepResearchOutcome, DeepResearchError> {
    match bootstrap_run(&request).await? {
        LaunchResolution::AlreadyCompleted(outcome) => Ok(outcome),
        LaunchResolution::Ready { run_lock, run } => {
            let database = run.database.clone();
            let outcome = Box::pin(run_bootstrapped(request, *run)).await;
            database.checkpoint_wal_truncate().await;
            drop(run_lock);
            outcome
        }
    }
}

async fn run_bootstrapped(
    request: DeepResearchRunRequest<'_>,
    bootstrapped: BootstrappedRun,
) -> Result<DeepResearchOutcome, DeepResearchError> {
    let BootstrappedRun {
        database,
        mut run_record,
        provider,
        model,
        thinking,
        profile,
        search_tools,
        fetch_tools,
    } = bootstrapped;
    let store = DeepResearchStore::new(&database);
    emit_event(&request.events, &store, &run_record, Some("plan"), true).await?;

    let run_cancel = request.cancel.child_token();
    let stage = StageContext {
        workspace_root: &request.workspace_root,
        store: &store,
        provider: provider.as_ref(),
        model: &model,
        thinking,
        events: &request.events,
        usage_recorder: request.usage_recorder.as_ref(),
        interrupt: &request.interrupt,
        cancel: &run_cancel,
        now: request.now,
    };
    let exploration_tools = ExplorationTools {
        tools: request.tools.as_ref(),
        approver: request.approver,
        output: request.output,
        call_entry: request.call_entry,
        search_tools: &search_tools,
        fetch_tools: &fetch_tools,
    };

    match Box::pin(execute_run_stages(
        &stage,
        &mut run_record,
        profile,
        &exploration_tools,
    ))
    .await
    {
        Ok(outcome) => Ok(outcome),
        Err(DeepResearchError::Interrupted) => {
            run_cancel.cancel();
            finish_interrupted(&request.events, &store, &mut run_record, request.now).await
        }
        Err(error) => {
            run_cancel.cancel();
            finish_failed(
                &request.events,
                &store,
                &mut run_record,
                &error,
                request.now,
            )
            .await;
            Err(error)
        }
    }
}

async fn execute_run_stages(
    stage: &StageContext<'_>,
    run_record: &mut DeepResearchRunRecord,
    profile: DepthProfile,
    tools: &ExplorationTools<'_>,
) -> Result<DeepResearchOutcome, DeepResearchError> {
    if stage.interrupt.load(Ordering::Relaxed) {
        return Err(DeepResearchError::Interrupted);
    }

    Box::pin(ensure_initial_plan(
        stage,
        run_record,
        profile,
        tools.search_tools,
        tools.fetch_tools,
    ))
    .await?;

    let stop_reason = Box::pin(run_exploration_loop(stage, run_record, tools)).await?;

    if stage.interrupt.load(Ordering::Relaxed) {
        return Err(DeepResearchError::Interrupted);
    }

    emit_event(
        stage.events,
        stage.store,
        run_record,
        Some("synthesize"),
        false,
    )
    .await?;

    let passages = load_retained_passages(stage.workspace_root, stage.store).await?;
    let passage_records: Vec<PassageRecord> =
        passages.iter().map(|entry| entry.record.clone()).collect();
    let sources = stage.store.sources().await?;

    let report = run_synthesize_step(stage, run_record, profile, &passages, stop_reason).await?;

    if stage.interrupt.load(Ordering::Relaxed) {
        return Err(DeepResearchError::Interrupted);
    }

    let (report, verification) = run_verify_and_repair(
        stage,
        run_record,
        report,
        &passages,
        &passage_records,
        &sources,
    )
    .await?;

    let final_budget = current_budget(stage.store, run_record).await?;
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
        project: &project_state_paths(stage.workspace_root),
    });

    run_record.state = DeepResearchRunState::Completed;
    run_record.stop_reason = Some(stop_reason);
    run_record.report_markdown = Some(markdown.clone());
    run_record.report_json = serde_json::to_string(&report).ok();
    run_record.updated_at = stage.now;
    run_record.ended_at = Some(stage.now);
    stage.store.update_run(run_record).await?;

    let summary = build_summary(
        run_record,
        Some("completed"),
        final_budget.tokens_spent,
        passage_records.len(),
    );
    stage.events.emit(SessionEvent::DeepResearchCompleted {
        deep_research: summary,
        notification: t!(
            crate::deep_research::strings::NOTIFICATION_COMPLETED,
            run_id = run_record.run_id.as_str(),
            reason = stop_reason.as_str(),
            spent = final_budget.tokens_spent.to_string(),
            budget = run_record.token_budget.to_string(),
            passages = passage_records.len().to_string()
        )
        .to_string(),
    });

    Ok(DeepResearchOutcome {
        run_id: run_record.run_id.clone(),
        depth: run_record.depth,
        state: DeepResearchRunState::Completed,
        stop_reason,
        tokens_spent: final_budget.tokens_spent,
        token_budget: run_record.token_budget,
        tool_calls: final_budget.tool_calls,
        passages_retained: passage_records.len(),
        report_markdown: markdown,
        verification,
    })
}
