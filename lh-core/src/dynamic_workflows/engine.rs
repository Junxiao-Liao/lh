use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use serde_json::Value as Json;
use tokio_util::sync::CancellationToken;

use crate::{
    agents::{ChildSpawner, SpawnApprover},
    configuration::SharedConfiguration,
    entry_tree::EntryOrdinal,
    lua::{InstructionBudget, from_lua, sandboxed_state},
    provider::{CatalogStore, ProviderSet},
    session_events::{
        DynamicWorkflowRunId, DynamicWorkflowRunState, DynamicWorkflowSummary, EventSink,
        SessionEvent,
    },
    store::{SessionDatabase, TimestampMs},
    tools::Approver,
};

use super::{
    error::DynamicWorkflowsError,
    primitives::{
        self, DYNAMIC_WORKFLOW_INSTRUCTION_BUDGET, DYNAMIC_WORKFLOW_MEMORY_LIMIT, RunInner,
        RunState,
    },
    scheduler,
    script::DynamicWorkflowOrigin,
    store::{DynamicWorkflowRunRecord, DynamicWorkflowStore},
};

pub struct DynamicWorkflowRun<'a> {
    pub run_id: Option<DynamicWorkflowRunId>,
    pub name: String,
    pub origin: DynamicWorkflowOrigin,
    pub script: String,
    pub arguments: Json,
    pub budget_tokens: Option<u64>,
    pub approver: Approver<'a>,
    pub call_entry: EntryOrdinal,
    pub spawner: Arc<dyn ChildSpawner>,
    pub configuration: SharedConfiguration,
    pub catalog: CatalogStore,
    pub providers: ProviderSet,
    pub database: SessionDatabase,
    pub events: Arc<dyn EventSink>,
    pub interrupt: Arc<AtomicBool>,
    pub cancel: CancellationToken,
    pub now: TimestampMs,
}

pub struct DynamicWorkflowOutcome {
    pub run_id: DynamicWorkflowRunId,
    pub state: DynamicWorkflowRunState,
    pub result: Option<String>,
}

struct PreparedRun {
    run_id: DynamicWorkflowRunId,
    name: String,
    script: String,
    arguments: Json,
    budget_tokens: Option<u64>,
    replay: Vec<super::store::DynamicWorkflowChildRecord>,
}

async fn load_or_create_run(
    store: &DynamicWorkflowStore,
    request: &DynamicWorkflowRun<'_>,
) -> Result<PreparedRun, DynamicWorkflowsError> {
    if let Some(run_id) = &request.run_id {
        let record =
            store
                .run(run_id)
                .await?
                .ok_or_else(|| DynamicWorkflowsError::RunNotFound {
                    run_id: run_id.as_str().to_owned(),
                })?;
        let children = store.children(run_id).await?;
        store
            .set_run_state(run_id, DynamicWorkflowRunState::Running, None, None)
            .await?;
        return Ok(PreparedRun {
            run_id: record.run_id,
            name: record.name,
            script: record.script,
            arguments: serde_json::from_str(&record.arguments).unwrap_or(Json::Null),
            budget_tokens: record.budget_tokens,
            replay: children,
        });
    }
    let run_id = DynamicWorkflowRunId::new(format!("wf-{}", uuid::Uuid::new_v4().simple()))?;
    store
        .record_run(&DynamicWorkflowRunRecord {
            run_id: run_id.clone(),
            name: request.name.clone(),
            origin: request.origin,
            script: request.script.clone(),
            arguments: serde_json::to_string(&request.arguments).unwrap_or_default(),
            backend: Some(crate::agents::BUILTIN_BACKEND.to_owned()),
            budget_tokens: request.budget_tokens,
            state: DynamicWorkflowRunState::Running,
            result: None,
            created_at: request.now,
            ended_at: None,
        })
        .await?;
    Ok(PreparedRun {
        run_id,
        name: request.name.clone(),
        script: request.script.clone(),
        arguments: request.arguments.clone(),
        budget_tokens: request.budget_tokens,
        replay: Vec::new(),
    })
}

pub(crate) async fn run(
    request: DynamicWorkflowRun<'_>,
) -> Result<DynamicWorkflowOutcome, DynamicWorkflowsError> {
    let store = DynamicWorkflowStore::new(&request.database);
    let PreparedRun {
        run_id,
        name,
        script,
        arguments,
        budget_tokens,
        replay,
    } = load_or_create_run(&store, &request).await?;
    let state = Arc::new(RunState {
        run_id: run_id.clone(),
        run_name: name.clone(),
        store: store.clone(),
        spawner: Arc::clone(&request.spawner),
        configuration: request.configuration.clone(),
        catalog: request.catalog.clone(),
        providers: request.providers.clone(),
        events: Arc::clone(&request.events),
        interrupt: Arc::clone(&request.interrupt),
        cancel: request.cancel.clone(),
        budget_tokens,
        inner: std::sync::Mutex::new(RunInner {
            replay_valid: !replay.is_empty(),
            replay,
            ..RunInner::default()
        }),
    });
    request.events.emit(SessionEvent::DynamicWorkflowStarted {
        dynamic_workflow: state.summary(DynamicWorkflowRunState::Running),
    });
    let executed = Box::pin(execute(&request, &state, &script, &arguments)).await;
    if executed.is_err() {
        state.cancel.cancel();
        let children = state.lock().children.clone();
        for child_id in children {
            request.spawner.interrupt_child(&child_id);
        }
    }
    let (run_state, result) = match executed {
        Ok(result) => (DynamicWorkflowRunState::Completed, Some(result)),
        Err(DynamicWorkflowsError::Interrupted) => (DynamicWorkflowRunState::Interrupted, None),
        Err(_) if request.interrupt.load(Ordering::Relaxed) => {
            (DynamicWorkflowRunState::Interrupted, None)
        }
        Err(error) => (DynamicWorkflowRunState::Failed, Some(error.to_string())),
    };
    store
        .set_run_state(&run_id, run_state, result.as_deref(), Some(request.now))
        .await?;
    request.events.emit(SessionEvent::DynamicWorkflowCompleted {
        dynamic_workflow: DynamicWorkflowSummary {
            run_id: run_id.clone(),
            name,
            state: run_state,
            phase: state.lock().phase.clone(),
        },
        notification: String::new(),
    });
    Ok(DynamicWorkflowOutcome {
        run_id,
        state: run_state,
        result,
    })
}

async fn execute(
    request: &DynamicWorkflowRun<'_>,
    state: &Arc<RunState>,
    script: &str,
    arguments: &Json,
) -> Result<String, DynamicWorkflowsError> {
    let budget = InstructionBudget::new(
        DYNAMIC_WORKFLOW_INSTRUCTION_BUDGET,
        Arc::clone(&request.interrupt),
    );
    let lua = sandboxed_state(DYNAMIC_WORKFLOW_MEMORY_LIMIT, &budget).map_err(|error| {
        DynamicWorkflowsError::Script {
            detail: error.to_string(),
        }
    })?;
    primitives::bind(&lua, Arc::clone(state)).map_err(|error| DynamicWorkflowsError::Script {
        detail: error.to_string(),
    })?;
    lua.load(primitives::PRELUDE)
        .exec()
        .map_err(|error| DynamicWorkflowsError::Script {
            detail: error.to_string(),
        })?;
    let main = lua
        .load(script)
        .into_function()
        .map_err(|error| DynamicWorkflowsError::Script {
            detail: error.to_string(),
        })?;
    let thread = lua
        .create_thread(main)
        .map_err(|error| DynamicWorkflowsError::Script {
            detail: error.to_string(),
        })?;
    let args =
        crate::lua::to_lua(&lua, arguments).map_err(|error| DynamicWorkflowsError::Script {
            detail: error.to_string(),
        })?;
    let approver = SpawnApprover {
        approver: request.approver,
        cancel: request.cancel.clone(),
        call_entry: request.call_entry,
        now: request.now,
    };
    let values = Box::pin(scheduler::drive_threads(scheduler::DriveThreadsRequest {
        lua: &lua,
        state,
        approver: &approver,
        call_entry: request.call_entry,
        now: request.now,
        threads: vec![thread],
        initial: vec![vec![args]],
    }))
    .await?;
    let final_value = values.into_iter().next().unwrap_or(mlua::Value::Nil);
    let json = from_lua(final_value).map_err(|error| DynamicWorkflowsError::Script {
        detail: error.to_string(),
    })?;
    Ok(match json {
        Json::String(text) => text,
        other => other.to_string(),
    })
}
