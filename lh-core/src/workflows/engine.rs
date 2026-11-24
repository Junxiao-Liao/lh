//! One workflow run: records the run, loads the sandboxed script state with
//! the orchestration primitives, drives the script's main thread and records
//! the outcome. A resume loads the stored script, arguments and child starts
//! and replays them through the same driver.

use std::sync::{Arc, atomic::AtomicBool};

use serde_json::Value as Json;

use crate::{
    agents::{ChildSpawner, SpawnApprover},
    configuration::SharedConfiguration,
    entry_tree::EntryOrdinal,
    lua::{InstructionBudget, from_lua, sandboxed_state},
    provider::{CatalogStore, ProviderSet},
    session_events::{EventSink, SessionEvent, WorkflowRunId, WorkflowRunState, WorkflowSummary},
    store::{SessionDatabase, TimestampMs},
    tools::Approver,
};

use super::{
    error::WorkflowsError,
    primitives::{self, RunInner, RunState, WORKFLOW_INSTRUCTION_BUDGET, WORKFLOW_MEMORY_LIMIT},
    scheduler,
    script::WorkflowOrigin,
    store::{WorkflowRunRecord, WorkflowStore},
};

pub struct WorkflowRun<'a> {
    /// `Some` resumes the stored run: its script, arguments, budget and child
    /// starts come from the record, not the caller.
    pub run_id: Option<WorkflowRunId>,
    pub name: String,
    pub origin: WorkflowOrigin,
    pub script: String,
    pub arguments: Json,
    pub backend: Option<String>,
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
    pub now: TimestampMs,
}

pub struct WorkflowOutcome {
    pub run_id: WorkflowRunId,
    pub state: WorkflowRunState,
    pub result: Option<String>,
}

pub async fn run(request: WorkflowRun<'_>) -> Result<WorkflowOutcome, WorkflowsError> {
    let store = WorkflowStore::new(&request.database);
    let loaded = match &request.run_id {
        Some(run_id) => {
            let record = store
                .run(run_id)
                .await?
                .ok_or_else(|| WorkflowsError::RunNotFound {
                    run_id: run_id.as_str().to_owned(),
                })?;
            let children = store.children(run_id).await?;
            Some((record, children))
        }
        None => None,
    };
    let (run_id, name, origin, script, arguments, backend, budget_tokens, replay) = match loaded {
        Some((record, children)) => (
            record.run_id.clone(),
            record.name.clone(),
            record.origin,
            record.script.clone(),
            serde_json::from_str(&record.arguments).unwrap_or(Json::Null),
            record.backend.clone(),
            record.budget_tokens,
            children,
        ),
        None => {
            let run_id =
                WorkflowRunId::new(format!("wf-{}", uuid::Uuid::new_v4().simple()))?;
            (
                run_id,
                request.name.clone(),
                request.origin,
                request.script.clone(),
                request.arguments.clone(),
                request.backend.clone(),
                request.budget_tokens,
                Vec::new(),
            )
        }
    };
    if request.run_id.is_none() {
        store
            .record_run(&WorkflowRunRecord {
                run_id: run_id.clone(),
                name: name.clone(),
                origin,
                script: script.clone(),
                arguments: serde_json::to_string(&arguments).unwrap_or_default(),
                backend: backend.clone(),
                budget_tokens,
                state: WorkflowRunState::Running,
                result: None,
                created_at: request.now,
                ended_at: None,
            })
            .await?;
    } else {
        store
            .set_run_state(&run_id, WorkflowRunState::Running, None, None)
            .await?;
    }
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
        backend,
        budget_tokens,
        inner: std::sync::Mutex::new(RunInner {
            replay_valid: !replay.is_empty(),
            replay,
            ..RunInner::default()
        }),
    });
    request.events.emit(SessionEvent::WorkflowStarted {
        workflow: state.summary(WorkflowRunState::Running),
    });
    let executed = execute(&request, &state, &script, &arguments).await;
    if executed.is_err() {
        let children = state.lock().children.clone();
        for child_id in children {
            request.spawner.interrupt_child(&child_id);
        }
    }
    let (run_state, result) = match executed {
        Ok(result) => (WorkflowRunState::Completed, Some(result)),
        Err(WorkflowsError::Interrupted) => (WorkflowRunState::Interrupted, None),
        Err(error) => (WorkflowRunState::Failed, Some(error.to_string())),
    };
    let _ = store
        .set_run_state(&run_id, run_state, result.as_deref(), Some(request.now))
        .await;
    request.events.emit(SessionEvent::WorkflowCompleted {
        workflow: WorkflowSummary {
            run_id: run_id.clone(),
            name,
            state: run_state,
            phase: state.lock().phase.clone(),
        },
        notification: String::new(),
    });
    Ok(WorkflowOutcome {
        run_id,
        state: run_state,
        result,
    })
}

async fn execute(
    request: &WorkflowRun<'_>,
    state: &Arc<RunState>,
    script: &str,
    arguments: &Json,
) -> Result<String, WorkflowsError> {
    let budget = InstructionBudget::new(
        WORKFLOW_INSTRUCTION_BUDGET,
        Arc::clone(&request.interrupt),
    );
    let lua = sandboxed_state(WORKFLOW_MEMORY_LIMIT, &budget).map_err(|error| {
        WorkflowsError::Script {
            detail: error.to_string(),
        }
    })?;
    primitives::bind(&lua, Arc::clone(state)).map_err(|error| WorkflowsError::Script {
        detail: error.to_string(),
    })?;
    lua.load(primitives::PRELUDE)
        .exec()
        .map_err(|error| WorkflowsError::Script {
            detail: error.to_string(),
        })?;
    let main = lua
        .load(script)
        .into_function()
        .map_err(|error| WorkflowsError::Script {
            detail: error.to_string(),
        })?;
    let thread = lua.create_thread(main).map_err(|error| WorkflowsError::Script {
        detail: error.to_string(),
    })?;
    let args = crate::lua::to_lua(&lua, arguments).map_err(|error| WorkflowsError::Script {
        detail: error.to_string(),
    })?;
    let approver = SpawnApprover {
        approver: request.approver,
        call_entry: request.call_entry,
        now: request.now,
    };
    let values = scheduler::drive_threads(
        &lua,
        state,
        &approver,
        request.call_entry,
        request.now,
        vec![thread],
        vec![vec![args]],
    )
    .await?;
    let final_value = values.into_iter().next().unwrap_or(mlua::Value::Nil);
    let json = from_lua(final_value).map_err(|error| WorkflowsError::Script {
        detail: error.to_string(),
    })?;
    Ok(match json {
        Json::String(text) => text,
        other => other.to_string(),
    })
}