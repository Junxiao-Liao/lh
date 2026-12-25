use rust_i18n::t;
use std::sync::{Arc, atomic::Ordering};

use crate::{
    agents::ChildSpawner,
    deep_research::{
        DeepResearchLaunch, DeepResearchListing, DeepResearchOutcome, DeepResearchRunRequest,
        DeepResearchUsageRecorder, PassageId, RetainedPassage,
    },
    dynamic_workflows::{
        DynamicWorkflowOrigin, DynamicWorkflowOutcome, DynamicWorkflowRun, DynamicWorkflowsError,
    },
    entry_tree::{EntryKind, text_payload},
    session_events::{DeepResearchRunId, DynamicWorkflowRunId},
    store::TimestampMs,
};

use crate::session::turn_loop::{
    engine::{NativeDelegation, SessionEngine},
    error::TurnLoopError,
    subtask::{self, SubtaskOutcome, SubtaskRequest},
    tool_wiring::SessionDeepResearchUsageRecorder,
};

pub(in crate::session::turn_loop) async fn request_subtask(
    engine: &SessionEngine,
    request: SubtaskRequest,
    now: TimestampMs,
) -> Result<SubtaskOutcome, TurnLoopError> {
    if engine.turn_active.load(Ordering::Relaxed) {
        subtask::park(engine, request);
        return Ok(SubtaskOutcome::Pending);
    }
    Box::pin(subtask::run(engine, &request, now)).await
}

pub struct DynamicWorkflowRequest {
    pub name: String,
    pub origin: DynamicWorkflowOrigin,
    pub script: String,
    pub arguments: serde_json::Value,
    pub budget_tokens: Option<u64>,
    pub resume: Option<DynamicWorkflowRunId>,
}

pub(in crate::session::turn_loop) async fn run_dynamic_workflow(
    engine: &SessionEngine,
    request: DynamicWorkflowRequest,
    now: TimestampMs,
) -> Result<DynamicWorkflowOutcome, TurnLoopError> {
    let DynamicWorkflowRequest {
        name,
        origin,
        script,
        arguments,
        budget_tokens,
        resume,
    } = request;
    let unavailable = || {
        TurnLoopError::DynamicWorkflows(DynamicWorkflowsError::Script {
            detail: t!(crate::session::strings::DELEGATION_UNAVAILABLE).to_string(),
        })
    };
    let Some(children) = &engine.children else {
        return Err(unavailable());
    };
    let Some(factory) = &engine.provider_factory else {
        return Err(unavailable());
    };
    let call_entry = match engine
        .entry_tree
        .active_leaf()
        .await
        .map_err(TurnLoopError::EntryTree)?
    {
        Some(leaf) => leaf,
        None => {
            let entry = engine
                .entry_tree
                .append(
                    EntryKind::UserMessage,
                    &text_payload(&format!("/dynamic-workflow {name}"))
                        .map_err(TurnLoopError::EntryTree)?,
                    now,
                )
                .await
                .map_err(TurnLoopError::EntryTree)?;
            engine.context_cache.push_entry(entry.clone());
            entry.ordinal
        }
    };
    Box::pin(crate::dynamic_workflows::run(DynamicWorkflowRun {
        run_id: resume,
        name,
        origin,
        script,
        arguments,
        budget_tokens,
        approver: engine.approval.approver(),
        call_entry,
        spawner: Arc::clone(children) as Arc<dyn ChildSpawner>,
        configuration: engine.configuration.clone(),
        catalog: engine.catalog.clone(),
        providers: factory.providers().clone(),
        database: engine.database.clone(),
        events: Arc::clone(&engine.events),
        interrupt: engine.interrupt_signal.flag(),
        cancel: engine.interrupt_signal.token().child_token(),
        now,
    }))
    .await
    .map_err(TurnLoopError::DynamicWorkflows)
}

pub(in crate::session::turn_loop) async fn run_deep_research(
    engine: &SessionEngine,
    mut launch: DeepResearchLaunch,
    now: TimestampMs,
) -> Result<DeepResearchOutcome, TurnLoopError> {
    if engine.native_delegation == NativeDelegation::Disabled {
        return Err(TurnLoopError::DelegationUnavailable);
    }
    let call_entry = match engine
        .entry_tree
        .active_leaf()
        .await
        .map_err(TurnLoopError::EntryTree)?
    {
        Some(leaf) => leaf,
        None => {
            let prompt_line = launch
                .question
                .as_deref()
                .map(|q| format!("/deep-research {q}"))
                .or_else(|| {
                    launch
                        .resume
                        .as_ref()
                        .map(|id| format!("/deep-research resume {}", id.as_str()))
                })
                .unwrap_or_else(|| "/deep-research".to_owned());
            let entry = engine
                .entry_tree
                .append(
                    EntryKind::UserMessage,
                    &text_payload(&prompt_line).map_err(TurnLoopError::EntryTree)?,
                    now,
                )
                .await
                .map_err(TurnLoopError::EntryTree)?;
            engine.context_cache.push_entry(entry.clone());
            entry.ordinal
        }
    };
    if launch.parent_session_id.is_none() {
        launch.parent_session_id = Some(engine.database.id().clone());
    }
    let model = engine
        .model
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let usage_recorder: Arc<dyn DeepResearchUsageRecorder> =
        Arc::new(SessionDeepResearchUsageRecorder::new(engine.usage.clone()));
    Box::pin(crate::deep_research::run(DeepResearchRunRequest {
        workspace_root: engine.workspace_root.clone(),
        launch,
        provider: Arc::clone(&engine.provider) as Arc<dyn crate::provider::Provider>,
        model,
        thinking: engine.thinking_value(),
        provider_factory: engine.provider_factory.clone(),
        configuration: engine.configuration.clone(),
        tools: Arc::clone(&engine.deep_research_tools),
        approver: engine.approval.approver(),
        call_entry,
        output: &engine.output_recorder,
        events: Arc::clone(&engine.events),
        usage_recorder: Some(usage_recorder),
        interrupt: engine.interrupt_signal.flag(),
        cancel: engine.interrupt_signal.token(),
        now,
    }))
    .await
    .map_err(TurnLoopError::DeepResearch)
}

pub(in crate::session::turn_loop) async fn list_deep_research_runs(
    engine: &SessionEngine,
) -> Vec<DeepResearchListing> {
    Box::pin(crate::deep_research::list_deep_research_runs(
        &engine.workspace_root,
    ))
    .await
}

pub(in crate::session::turn_loop) async fn read_deep_research_passage(
    engine: &SessionEngine,
    run_id: &DeepResearchRunId,
    passage_id: &PassageId,
) -> Result<RetainedPassage, TurnLoopError> {
    crate::deep_research::read_retained_passage(&engine.workspace_root, run_id, passage_id)
        .await
        .map_err(TurnLoopError::DeepResearch)
}
