use std::sync::Arc;

use serde_json::Value as Json;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_util::sync::CancellationToken;

use crate::{
    agents::{ChildSpawner, SpawnApprover},
    configuration::SharedConfiguration,
    entry_tree::EntryOrdinal,
    lua::{InstructionBudget, from_lua, sandboxed_state},
    provider::ProviderSet,
    session_events::{
        DynamicWorkflowAgentState, DynamicWorkflowRunId, DynamicWorkflowRunState, EventSink,
        SessionEvent,
    },
    store::{SessionDatabase, TimestampMs},
    tools::{Approver, json_text, tasks::current_timestamp},
};

use super::{
    active_runs::ActiveDynamicWorkflows,
    error::DynamicWorkflowsError,
    primitives::{
        self, AgentFailure, DYNAMIC_WORKFLOW_INSTRUCTION_BUDGET, RunInner, RunState,
        recorded_tokens,
    },
    scheduler,
    script::DynamicWorkflowOrigin,
    storage::{DynamicWorkflowAgentRecord, DynamicWorkflowRunRecord, DynamicWorkflowStore},
};

pub struct NewDynamicWorkflow {
    pub name: String,
    pub origin: DynamicWorkflowOrigin,
    pub script: String,
    pub arguments: Json,
}

pub enum DynamicWorkflowStart {
    New(NewDynamicWorkflow),
    Resumed {
        run_id: DynamicWorkflowRunId,
        corrected_script: Option<String>,
    },
}

pub struct DynamicWorkflowRun<'a> {
    pub start: DynamicWorkflowStart,
    pub budget_tokens: Option<u64>,
    pub approver: Approver<'a>,
    pub call_entry: EntryOrdinal,
    pub spawner: Arc<dyn ChildSpawner>,
    pub configuration: SharedConfiguration,
    pub providers: ProviderSet,
    pub database: SessionDatabase,
    pub events: Arc<dyn EventSink>,
    pub active: Arc<ActiveDynamicWorkflows>,
    pub cancel: CancellationToken,
    pub now: TimestampMs,
}

pub struct DynamicWorkflowOutcome {
    pub run_id: DynamicWorkflowRunId,
    pub name: String,
    pub state: DynamicWorkflowRunState,
    pub result: Option<String>,
    pub answered_calls: usize,
    pub failures: Vec<AgentFailure>,
    pub kept_reports: usize,
}

struct PreparedRun {
    name: String,
    script: String,
    arguments: Json,
    budget_tokens: Option<u64>,
    started_at: TimestampMs,
    earlier_agents: Vec<DynamicWorkflowAgentRecord>,
}

async fn load_run(
    store: &DynamicWorkflowStore,
    request: &DynamicWorkflowRun<'_>,
    run_id: &DynamicWorkflowRunId,
    corrected_script: Option<&str>,
) -> Result<PreparedRun, DynamicWorkflowsError> {
    let record = store
        .run(run_id)
        .await?
        .ok_or_else(|| DynamicWorkflowsError::RunNotFound {
            run_id: run_id.as_str().to_owned(),
        })?;
    store
        .end_unfinished_agents(run_id, current_timestamp())
        .await?;
    let mut earlier_agents = store.agents(run_id).await?;
    for agent in &mut earlier_agents {
        let may_miss_a_response =
            agent.tokens.is_none() || agent.state == DynamicWorkflowAgentState::Interrupted;
        if may_miss_a_response
            && agent.started_at.is_some()
            && let Some(tokens) =
                recorded_tokens(request.spawner.as_ref(), &agent.child_session_id).await
        {
            store
                .set_agent_tokens(run_id, agent.start_order, tokens)
                .await?;
            agent.tokens = Some(tokens);
        }
    }
    let budget_tokens = request.budget_tokens.or(record.budget_tokens);
    let started_at = started_at_when_resumed(&record, current_timestamp());
    let corrected_script = corrected_script.filter(|script| *script != record.script);
    if let Some(script) = corrected_script {
        store
            .correct_script(run_id, script, current_timestamp())
            .await?;
    }
    store.restart_run(run_id, budget_tokens, started_at).await?;
    Ok(PreparedRun {
        name: record.name,
        script: corrected_script.map_or(record.script, str::to_owned),
        arguments: serde_json::from_str(&record.arguments).unwrap_or(Json::Null),
        budget_tokens,
        started_at,
        earlier_agents,
    })
}

fn started_at_when_resumed(record: &DynamicWorkflowRunRecord, now: TimestampMs) -> TimestampMs {
    let time_worked = record
        .ended_at
        .map_or(0, |ended_at| ended_at.0.saturating_sub(record.created_at.0));
    TimestampMs(now.0.saturating_sub(time_worked.max(0)))
}

async fn create_run(
    store: &DynamicWorkflowStore,
    new: &NewDynamicWorkflow,
    budget_tokens: Option<u64>,
    run_id: &DynamicWorkflowRunId,
) -> Result<PreparedRun, DynamicWorkflowsError> {
    let started_at = current_timestamp();
    store
        .record_run(&DynamicWorkflowRunRecord {
            run_id: run_id.clone(),
            name: new.name.clone(),
            origin: new.origin,
            script: new.script.clone(),
            script_changed_at: None,
            arguments: serde_json::to_string(&new.arguments).unwrap_or_default(),
            backend: Some(crate::agents::BUILTIN_BACKEND.to_owned()),
            budget_tokens,
            state: DynamicWorkflowRunState::Running,
            result: None,
            created_at: started_at,
            ended_at: None,
        })
        .await?;
    Ok(PreparedRun {
        name: new.name.clone(),
        script: new.script.clone(),
        arguments: new.arguments.clone(),
        budget_tokens,
        started_at,
        earlier_agents: Vec::new(),
    })
}

pub(crate) async fn run(
    request: DynamicWorkflowRun<'_>,
) -> Result<DynamicWorkflowOutcome, DynamicWorkflowsError> {
    let store = DynamicWorkflowStore::new(&request.database);
    let run_id = match &request.start {
        DynamicWorkflowStart::Resumed { run_id, .. } => run_id.clone(),
        DynamicWorkflowStart::New(_) => {
            DynamicWorkflowRunId::new(format!("wf-{}", uuid::Uuid::new_v4().simple()))?
        }
    };
    let (active_run, agent_stops) =
        request
            .active
            .begin(&run_id, &request.cancel)
            .ok_or_else(|| DynamicWorkflowsError::AlreadyRunning {
                run_id: run_id.as_str().to_owned(),
            })?;
    let PreparedRun {
        name,
        script,
        arguments,
        budget_tokens,
        started_at,
        earlier_agents,
    } = match &request.start {
        DynamicWorkflowStart::Resumed {
            corrected_script, ..
        } => load_run(&store, &request, &run_id, corrected_script.as_deref()).await?,
        DynamicWorkflowStart::New(new) => {
            create_run(&store, new, request.budget_tokens, &run_id).await?
        }
    };
    let state = Arc::new(RunState {
        run_id: run_id.clone(),
        run_name: name.clone(),
        store: store.clone(),
        spawner: Arc::clone(&request.spawner),
        configuration: request.configuration.clone(),
        providers: request.providers.clone(),
        events: Arc::clone(&request.events),
        cancel: active_run.stop.child_token(),
        budget_tokens,
        started_at,
        inner: std::sync::Mutex::new(RunInner {
            next_start_order: earlier_agents
                .last()
                .map_or(0, |agent| agent.start_order + 1),
            started_agents: earlier_agents
                .iter()
                .filter(|agent| agent.started_at.is_some())
                .count(),
            tokens_by_agent: earlier_agents
                .iter()
                .filter_map(|agent| Some((agent.start_order, agent.tokens?)))
                .collect(),
            earlier_agents,
            ..RunInner::default()
        }),
    });
    request.events.emit(SessionEvent::DynamicWorkflowStarted {
        dynamic_workflow: state.summary(DynamicWorkflowRunState::Running),
    });
    let executed = Box::pin(execute(&request, &state, &script, &arguments, agent_stops)).await;
    let (run_state, result) = match executed {
        Ok(result) => (DynamicWorkflowRunState::Completed, Some(result)),
        Err(DynamicWorkflowsError::Interrupted) => (DynamicWorkflowRunState::Interrupted, None),
        Err(_) if active_run.stop.is_cancelled() => (DynamicWorkflowRunState::Interrupted, None),
        Err(error) => (DynamicWorkflowRunState::Failed, Some(error.to_string())),
    };
    let ended_at = current_timestamp();
    for agent in store.end_unfinished_agents(&run_id, ended_at).await? {
        state.announce_agent(agent.summary());
    }
    store
        .set_run_state(&run_id, run_state, result.as_deref(), Some(ended_at))
        .await?;
    request.events.emit(SessionEvent::DynamicWorkflowCompleted {
        dynamic_workflow: state.summary(run_state),
        notification: String::new(),
    });
    let kept_reports = store.kept_reports(&run_id).await?;
    let mut inner = state.lock();
    Ok(DynamicWorkflowOutcome {
        run_id,
        name,
        state: run_state,
        result,
        answered_calls: inner.answered_calls,
        failures: std::mem::take(&mut inner.failures),
        kept_reports,
    })
}

async fn execute(
    request: &DynamicWorkflowRun<'_>,
    state: &Arc<RunState>,
    script: &str,
    arguments: &Json,
    agent_stops: UnboundedReceiver<i64>,
) -> Result<String, DynamicWorkflowsError> {
    let budget = InstructionBudget::for_blocking_call(
        DYNAMIC_WORKFLOW_INSTRUCTION_BUDGET,
        state.cancel.clone(),
    );
    let lua = sandboxed_state(&budget).map_err(|error| DynamicWorkflowsError::Script {
        detail: error.to_string(),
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
        .set_name("=script")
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
        cancel: state.cancel.clone(),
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
        agent_stops,
    }))
    .await?;
    let final_value = values.into_iter().next().unwrap_or(mlua::Value::Nil);
    let json = from_lua(final_value).map_err(|error| DynamicWorkflowsError::Script {
        detail: error.to_string(),
    })?;
    Ok(match json {
        Json::String(text) => text,
        other => json_text(&other),
    })
}
