use rust_i18n::t;
use std::sync::{Arc, atomic::Ordering};

use crate::{
    agents::ChildSpawner,
    dynamic_workflows::{
        DynamicWorkflowOrigin, DynamicWorkflowOutcome, DynamicWorkflowRun, DynamicWorkflowStart,
        DynamicWorkflowsError, NewDynamicWorkflow,
    },
    entry_tree::{EntryKind, text_payload},
    session_events::DynamicWorkflowRunId,
    store::TimestampMs,
};

use crate::session::turn_loop::{
    engine::SessionEngine,
    error::TurnLoopError,
    subtask::{self, SubtaskOutcome, SubtaskRequest},
};

pub(in crate::session::turn_loop) async fn request_subtask(
    engine: &SessionEngine,
    request: SubtaskRequest,
    now: TimestampMs,
) -> Result<SubtaskOutcome, TurnLoopError> {
    match leave_to_running_turn(engine, request) {
        None => Ok(SubtaskOutcome::Pending),
        Some(request) => Box::pin(subtask::run(engine, &request, now)).await,
    }
}

pub(in crate::session::turn_loop) fn leave_to_running_turn(
    engine: &SessionEngine,
    request: SubtaskRequest,
) -> Option<SubtaskRequest> {
    if !engine.turn_active.load(Ordering::Relaxed) {
        return Some(request);
    }
    subtask::wait_for_turn_end(engine, request);
    None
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
    let start = match resume {
        Some(run_id) => DynamicWorkflowStart::Resumed {
            run_id,
            corrected_script: None,
        },
        None => DynamicWorkflowStart::New(NewDynamicWorkflow {
            name,
            origin,
            script,
            arguments,
        }),
    };
    Box::pin(crate::dynamic_workflows::run(DynamicWorkflowRun {
        start,
        budget_tokens,
        approver: engine.approval.approver(),
        call_entry,
        spawner: Arc::clone(children) as Arc<dyn ChildSpawner>,
        configuration: engine.configuration.clone(),
        providers: factory.providers().clone(),
        database: engine.database.clone(),
        events: Arc::clone(&engine.events),
        active: Arc::clone(&engine.active_dynamic_workflows),
        cancel: engine.interrupt_signal.token(),
        now,
    }))
    .await
    .map_err(TurnLoopError::DynamicWorkflows)
}
