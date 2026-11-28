use std::sync::{Arc, atomic::Ordering};

use mlua::{Function, Lua, Thread, Value, thread::ThreadStatus};
use serde_json::Value as Json;
use tokio::sync::mpsc;

use crate::{
    agents::{
        ChildRunResult, ChildSpawnOutcome, ChildSpawnRequest, ResolvedTarget, SpawnApprover,
        configured_effort_override, keys::SubagentsDefaultModelKey, resolve_with_default,
    },
    entry_tree::EntryOrdinal,
    lua::from_lua,
    provider::{ModelReference, ThinkingValue, keys::ModelKey},
    session_events::{TaskState, WorkflowRunState},
    store::TimestampMs,
    tools::{
        Action, DEFAULT_OUTPUT_LIMITS, Decision, WorkflowFanoutAction, bound_head,
    },
};

use super::{
    backend,
    error::WorkflowsError,
    keys::{WorkflowsDefaultEffortKey, WorkflowsDefaultModelKey},
    primitives::{FANOUT_ASK_THRESHOLD, RunState, SCHEMA_RETRIES, report_value},
    replay::{self, ReplayDecision},
    schema,
    store::WorkflowChildRecord,
};

const PIPELINE_ITEM_CHUNK: &str = "local stages, item, index = ...
local result = item
for _, stage in ipairs(stages) do
  result = stage(result, item, index)
end
return result";

pub enum ChildOutcome {
    Report { report: String, value: Option<Json> },
    Failure { status: TaskState, report: String },
}

enum Slot {
    Ready(Vec<Value>),
    Waiting,
    Done(Value),
}

pub struct SpawnPrepared {
    request: ChildSpawnRequest,
    digest: String,
    start_order: i64,
    label: String,
    schema: Option<Json>,
    phase: Option<String>,
}

enum Prepared {
    Replayed { report: String, value: Option<Json> },
    Spawn(Box<SpawnPrepared>),
}

#[allow(clippy::too_many_arguments)]
pub async fn drive_threads(
    lua: &Lua,
    state: &Arc<RunState>,
    approver: &SpawnApprover<'_>,
    call_entry: EntryOrdinal,
    now: TimestampMs,
    threads: Vec<Thread>,
    initial: Vec<Vec<Value>>,
) -> Result<Vec<Value>, WorkflowsError> {
    let (sender, mut receiver) = mpsc::unbounded_channel::<(usize, ChildOutcome)>();
    let mut slots: Vec<Slot> = initial.into_iter().map(Slot::Ready).collect();
    loop {
        if state.interrupt.load(Ordering::Relaxed) {
            return Err(WorkflowsError::Interrupted);
        }
        let mut progressed = false;
        for index in 0..threads.len() {
            let args = match &slots[index] {
                Slot::Ready(args) => args.clone(),
                _ => continue,
            };
            progressed = true;
            let yielded: Value = threads[index]
                .resume(mlua::MultiValue::from_vec(args))
                .map_err(|error| WorkflowsError::Script {
                    detail: error.to_string(),
                })?;
            match threads[index].status() {
                ThreadStatus::Finished => slots[index] = Slot::Done(yielded),
                ThreadStatus::Resumable => {
                    let request = yielded.as_table().ok_or_else(|| WorkflowsError::Script {
                        detail: "a yielded request must be a table".to_owned(),
                    })?;
                    let kind: String = request.get("kind").map_err(|error| WorkflowsError::Script {
                        detail: error.to_string(),
                    })?;
                    match kind.as_str() {
                        "agent" => {
                            let options: Value =
                                request.get("options").map_err(|error| WorkflowsError::Script {
                                    detail: error.to_string(),
                                })?;
                            let options = from_lua(options).map_err(|error| WorkflowsError::Script {
                                detail: error.to_string(),
                            })?;
                            match prepare_child(state, approver, &options, call_entry, now).await? {
                                Prepared::Replayed { report, value } => {
                                    let value = report_value(lua, &report, value.as_ref())
                                        .map_err(|error| WorkflowsError::Script {
                                            detail: error.to_string(),
                                        })?;
                                    slots[index] = Slot::Ready(vec![value]);
                                }
                                Prepared::Spawn(prepared) => {
                                    let task_state = Arc::clone(state);
                                    let task_sender = sender.clone();
                                    tokio::spawn(async move {
                                        let outcome =
                                            execute_child(task_state, *prepared, call_entry, now)
                                                .await;
                                        let _ = task_sender.send((index, outcome));
                                    });
                                    slots[index] = Slot::Waiting;
                                }
                            }
                        }
                        "parallel" => {
                            let thunks: mlua::Table =
                                request.get("thunks").map_err(|error| WorkflowsError::Script {
                                    detail: error.to_string(),
                                })?;
                            let mut sub_threads = Vec::new();
                            let mut sub_initial = Vec::new();
                            for thunk in thunks.sequence_values::<Function>() {
                                let thunk = thunk.map_err(|error| WorkflowsError::Script {
                                    detail: error.to_string(),
                                })?;
                                sub_threads.push(lua.create_thread(thunk).map_err(|error| {
                                    WorkflowsError::Script {
                                        detail: error.to_string(),
                                    }
                                })?);
                                sub_initial.push(Vec::new());
                            }
                            let results = Box::pin(drive_threads(
                                lua,
                                state,
                                approver,
                                call_entry,
                                now,
                                sub_threads,
                                sub_initial,
                            ))
                            .await?;
                            slots[index] = Slot::Ready(vec![sequence_table(lua, results)?]);
                        }
                        "pipeline" => {
                            let items: mlua::Table =
                                request.get("items").map_err(|error| WorkflowsError::Script {
                                    detail: error.to_string(),
                                })?;
                            let stages: mlua::Table =
                                request.get("stages").map_err(|error| WorkflowsError::Script {
                                    detail: error.to_string(),
                                })?;
                            let wrapper = lua
                                .load(PIPELINE_ITEM_CHUNK)
                                .into_function()
                                .map_err(|error| WorkflowsError::Script {
                                    detail: error.to_string(),
                                })?;
                            let mut sub_threads = Vec::new();
                            let mut sub_initial = Vec::new();
                            for (index, item) in items.sequence_values::<Value>().enumerate() {
                                let item = item.map_err(|error| WorkflowsError::Script {
                                    detail: error.to_string(),
                                })?;
                                sub_threads.push(lua.create_thread(wrapper.clone()).map_err(
                                    |error| WorkflowsError::Script {
                                        detail: error.to_string(),
                                    },
                                )?);
                                sub_initial.push(vec![
                                    Value::Table(stages.clone()),
                                    item,
                                    Value::Integer(index as i64 + 1),
                                ]);
                            }
                            let results = Box::pin(drive_threads(
                                lua,
                                state,
                                approver,
                                call_entry,
                                now,
                                sub_threads,
                                sub_initial,
                            ))
                            .await?;
                            slots[index] = Slot::Ready(vec![sequence_table(lua, results)?]);
                        }
                        other => {
                            return Err(WorkflowsError::Script {
                                detail: format!("unknown orchestration request {other}"),
                            });
                        }
                    }
                }
                status => {
                    return Err(WorkflowsError::Script {
                        detail: format!("script thread in unexpected state {status:?}"),
                    });
                }
            }
        }
        if slots.iter().all(|slot| matches!(slot, Slot::Done(_))) {
            return Ok(slots
                .into_iter()
                .map(|slot| match slot {
                    Slot::Done(value) => value,
                    _ => Value::Nil,
                })
                .collect());
        }
        if progressed {
            continue;
        }
        let received = loop {
            if state.interrupt.load(Ordering::Relaxed) {
                return Err(WorkflowsError::Interrupted);
            }
            tokio::select! {
                message = receiver.recv() => break message,
                () = tokio::time::sleep(std::time::Duration::from_millis(20)) => {}
            }
        };
        let (index, outcome) = received.ok_or_else(|| WorkflowsError::Script {
            detail: "a child task was lost".to_owned(),
        })?;
        let value = outcome_value(lua, outcome).map_err(|error| WorkflowsError::Script {
            detail: error.to_string(),
        })?;
        slots[index] = Slot::Ready(vec![value]);
    }
}

fn sequence_table(lua: &Lua, values: Vec<Value>) -> Result<Value, WorkflowsError> {
    let table = lua.create_table().map_err(|error| WorkflowsError::Script {
        detail: error.to_string(),
    })?;
    for (index, value) in values.into_iter().enumerate() {
        table
            .raw_set(index as i64 + 1, value)
            .map_err(|error| WorkflowsError::Script {
                detail: error.to_string(),
            })?;
    }
    Ok(Value::Table(table))
}

fn outcome_value(lua: &Lua, outcome: ChildOutcome) -> Result<Value, crate::lua::LuaError> {
    match outcome {
        ChildOutcome::Report { report, value } => report_value(lua, &report, value.as_ref()),
        ChildOutcome::Failure { status, report } => {
            let table = lua.create_table()?;
            table.raw_set("failure", true)?;
            table.raw_set("status", status.as_str())?;
            table.raw_set("report", report)?;
            Ok(Value::Table(table))
        }
    }
}

async fn prepare_child(
    state: &Arc<RunState>,
    approver: &SpawnApprover<'_>,
    options: &Json,
    call_entry: EntryOrdinal,
    now: TimestampMs,
) -> Result<Prepared, WorkflowsError> {
    let requested_agent = options
        .get("agent")
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_str()
                .filter(|agent| !agent.is_empty())
                .ok_or_else(|| WorkflowsError::Script {
                    detail: "agent must be a non-empty string".to_owned(),
                })
        })
        .transpose()?;
    let call_backend = options
        .get("backend")
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_str()
                .filter(|backend| !backend.is_empty())
                .ok_or_else(|| WorkflowsError::Script {
                    detail: "backend must be a non-empty string".to_owned(),
                })
        })
        .transpose()?;
    let prompt = options["prompt"]
        .as_str()
        .filter(|prompt| !prompt.is_empty())
        .ok_or_else(|| WorkflowsError::Script {
            detail: "agent requires a non-empty prompt".to_owned(),
        })?;
    let label = options["label"]
        .as_str()
        .filter(|label| !label.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| prompt.chars().take(100).collect());
    let requested = match options.get("model").filter(|value| !value.is_null()) {
        Some(value) => Some(
            value
                .as_str()
                .and_then(ModelReference::parse)
                .ok_or_else(|| WorkflowsError::Script {
                    detail: "model must be a provider/model reference".to_owned(),
                })?,
        ),
        None => None,
    };
    let schema = options
        .get("schema")
        .filter(|value| value.is_object())
        .cloned();
    let phase = options["phase"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| state.lock().phase.clone());
    let configuration = state.configuration.get();
    let (backend_name, target) = backend::resolve_child_target(
        &configuration,
        state.backend.as_deref(),
        call_backend,
        requested_agent,
    )
    .map_err(|detail| WorkflowsError::Script { detail })?;
    let (agent_name, model, effort, digest_model) = match target {
        ResolvedTarget::Lh(agent) => {
            let default_model = WorkflowsDefaultModelKey::resolve(&configuration)
                .or_else(|| SubagentsDefaultModelKey::resolve(&configuration))
                .or_else(|| ModelKey::resolve(&configuration));
            let resolved = resolve_with_default(
                &configuration,
                agent.name,
                requested.as_ref(),
                default_model,
            );
            let model = approver
                .authorize_resolved(
                    &configuration,
                    agent,
                    resolved,
                    &label,
                    &state.providers,
                    &state.catalog,
                )
                .await
                .map_err(|failure| WorkflowsError::Spawn {
                    detail: failure.to_string(),
                })?;
            let effort = WorkflowsDefaultEffortKey::resolve(&configuration)
                .or_else(|| configured_effort_override(&configuration, agent.name))
                .map(ThinkingValue::as_f64);
            let digest_model = model.as_str().to_owned();
            (agent.name.to_owned(), Some(model), effort, digest_model)
        }
        ResolvedTarget::External(entry) => {
            approver
                .authorize_external(&entry, requested.as_ref(), &label)
                .await
                .map_err(|failure| WorkflowsError::Spawn {
                    detail: failure.to_string(),
                })?;
            (entry.name, None, None, entry.command)
        }
    };
    let digest = replay::prompt_digest(
        backend_name.as_str(),
        &agent_name,
        prompt,
        &digest_model,
        schema.as_ref(),
    );
    let fanout = {
        let mut inner = state.lock();
        if inner.replay_valid {
            match replay::decide(&inner.replay, inner.start_order, &digest) {
                ReplayDecision::Stored { report } => {
                    let value = schema
                        .as_ref()
                        .and_then(|_| schema::parse_object(&report).ok());
                    inner.start_order += 1;
                    return Ok(Prepared::Replayed { report, value });
                }
                ReplayDecision::Rerun => inner.replay_valid = false,
            }
        }
        (inner.spawned >= FANOUT_ASK_THRESHOLD && !inner.fanout_approved).then(|| inner.spawned + 1)
    };
    if let Some(child_count) = fanout {
        let action = Action::WorkflowFanout(WorkflowFanoutAction {
            name: state.run_name.clone(),
            child_count,
        });
        match approver
            .approver
            .authorize(&action, call_entry, now)
            .await
        {
            Decision::Allowed { .. } => state.lock().fanout_approved = true,
            Decision::Denied { reason } => {
                return Err(WorkflowsError::FanoutDenied { reason });
            }
        }
    }
    let start_order = {
        let mut inner = state.lock();
        let start_order = inner.start_order;
        inner.start_order += 1;
        inner.spawned += 1;
        start_order
    };
    Ok(Prepared::Spawn(Box::new(SpawnPrepared {
        request: ChildSpawnRequest {
            backend: backend_name.as_str().to_owned(),
            agent: agent_name,
            task: prompt.to_owned(),
            label: label.clone(),
            model,
            effort,
            background: true,
            notify_parent: false,
            child_id: None,
            call_entry,
            now,
        },
        digest,
        start_order,
        label,
        schema,
        phase,
    })))
}

async fn execute_child(
    state: Arc<RunState>,
    prepared: SpawnPrepared,
    call_entry: EntryOrdinal,
    now: TimestampMs,
) -> ChildOutcome {
    let (child_id, completion) = match state.spawner.spawn(prepared.request.clone()).await {
        Ok(ChildSpawnOutcome::Running { summary, completion }) => (summary.child_id, completion),
        Ok(ChildSpawnOutcome::Completed(result)) => {
            return finish_child(&state, &prepared, result).await;
        }
        Err(error) => {
            return ChildOutcome::Failure {
                status: TaskState::Failed,
                report: error.to_string(),
            };
        }
    };
    state.lock().children.push(child_id.clone());
    let _ = state
        .store
        .record_child(&WorkflowChildRecord {
            run_id: state.run_id.clone(),
            start_order: prepared.start_order,
            prompt_digest: prepared.digest.clone(),
            child_session_id: child_id.clone(),
            agent: prepared.request.agent.clone(),
            label: prepared.label.clone(),
            report: None,
            created_at: now,
        })
        .await;
    let mut summary = state.summary(WorkflowRunState::Running);
    summary.phase = prepared.phase.clone().or(summary.phase);
    state.events.emit(crate::session_events::SessionEvent::WorkflowUpdated {
        workflow: summary,
    });
    let Some(mut result) = completion.wait().await else {
        return ChildOutcome::Failure {
            status: TaskState::Unknown,
            report: "the child completion was lost".to_owned(),
        };
    };
    if let Some(schema) = &prepared.schema {
        let mut attempts = 0;
        while result.status == TaskState::Completed {
            let parsed = schema::parse_object(&result.report)
                .and_then(|value| schema::validate(schema, &value).map(|_| value));
            match parsed {
                Ok(value) => {
                    result.report = serde_json::to_string(&value).unwrap_or(result.report);
                    break;
                }
                Err(error) => {
                    attempts += 1;
                    if attempts > SCHEMA_RETRIES {
                        result.status = TaskState::Failed;
                        result.report = format!(
                            "{}\n[schema validation failed after {SCHEMA_RETRIES} retries: {error}]",
                            result.report
                        );
                        break;
                    }
                    let repair = format!(
                        "Your previous reply was not a valid JSON object for the required schema: {error}. Reply with only the corrected JSON object, no prose."
                    );
                    let continuation = ChildSpawnRequest {
                        task: repair,
                        child_id: Some(child_id.clone()),
                        call_entry,
                        now,
                        ..prepared.request.clone()
                    };
                    match state.spawner.spawn(continuation).await {
                        Ok(ChildSpawnOutcome::Running { completion, .. }) => {
                            match completion.wait().await {
                                Some(next) => result = next,
                                None => break,
                            }
                        }
                        Ok(ChildSpawnOutcome::Completed(next)) => result = next,
                        Err(error) => {
                            result.status = TaskState::Failed;
                            result.report = error.to_string();
                            break;
                        }
                    }
                }
            }
        }
    }
    finish_child(&state, &prepared, result).await
}

async fn finish_child(
    state: &Arc<RunState>,
    prepared: &SpawnPrepared,
    result: ChildRunResult,
) -> ChildOutcome {
    let bounded = bound_head(&result.report, &DEFAULT_OUTPUT_LIMITS);
    let report = bounded.text.unwrap_or_default();
    if result.status == TaskState::Completed {
        let _ = state
            .store
            .set_child_report(&state.run_id, prepared.start_order, &report)
            .await;
    }
    if let Some(usage) = result.usage {
        state.lock().spent_tokens += usage.total_input() + usage.output;
    }
    match result.status {
        TaskState::Completed => {
            let value = prepared
                .schema
                .as_ref()
                .and_then(|_| schema::parse_object(&report).ok());
            ChildOutcome::Report { report, value }
        }
        status => ChildOutcome::Failure { status, report },
    }
}

