use rust_i18n::t;
use std::{
    collections::VecDeque,
    sync::{Arc, atomic::Ordering},
};

use mlua::{Function, Lua, Thread, Value, thread::ThreadStatus};
use tokio::task::JoinSet;

use crate::{
    agents::SpawnApprover, entry_tree::EntryOrdinal, lua::from_lua, session_events::TaskState,
    store::TimestampMs,
};

use super::{
    child_execute::{ChildOutcome, execute_child},
    child_prepare::{NotStarted, Prepared, prepare_child},
    error::DynamicWorkflowsError,
    primitives::{RunState, report_value},
};

const PIPELINE_ITEM_CHUNK: &str = "local stages, item, index = ...
local result = item
for _, stage in ipairs(stages) do
  result = stage(result, item, index)
end
return result";

enum TaskSlot {
    Ready(Vec<Value>),
    WaitingChild,
    WaitingBarrier,
    Completed,
}

#[derive(Clone, Copy)]
enum TaskOwner {
    Root(usize),
    Barrier {
        barrier_id: usize,
        slot_index: usize,
    },
}

struct TaskEntry {
    thread: Option<Thread>,
    slot: TaskSlot,
    owner: TaskOwner,
}

struct Barrier {
    parent_task: usize,
    remaining: usize,
    results: Vec<Option<Value>>,
}

pub(super) struct DriveThreadsRequest<'a> {
    pub lua: &'a Lua,
    pub state: &'a Arc<RunState>,
    pub approver: &'a SpawnApprover<'a>,
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
    pub threads: Vec<Thread>,
    pub initial: Vec<Vec<Value>>,
}

pub(super) async fn drive_threads(
    request: DriveThreadsRequest<'_>,
) -> Result<Vec<Value>, DynamicWorkflowsError> {
    let state = request.state;
    let mut join_set: JoinSet<(usize, Result<ChildOutcome, DynamicWorkflowsError>)> =
        JoinSet::new();
    let result = Box::pin(drive_threads_inner(request, &mut join_set)).await;
    if result.is_err() {
        state.cancel.cancel();
        let children = state.lock().children.clone();
        for child_id in children {
            state.spawner.interrupt_child(&child_id);
        }
        drain_join_set(&mut join_set).await;
    }
    result
}

struct SchedulerState<'a> {
    lua: &'a Lua,
    state: &'a Arc<RunState>,
    approver: &'a SpawnApprover<'a>,
    call_entry: EntryOrdinal,
    now: TimestampMs,
    root_results: Vec<Option<Value>>,
    root_remaining: usize,
    tasks: Vec<TaskEntry>,
    ready_queue: VecDeque<usize>,
    barriers: Vec<Barrier>,
    pipeline_wrapper: Option<Function>,
}

async fn drive_threads_inner(
    request: DriveThreadsRequest<'_>,
    join_set: &mut JoinSet<(usize, Result<ChildOutcome, DynamicWorkflowsError>)>,
) -> Result<Vec<Value>, DynamicWorkflowsError> {
    let DriveThreadsRequest {
        lua,
        state,
        approver,
        call_entry,
        now,
        threads,
        initial,
    } = request;
    let root_count = threads.len();
    if root_count == 0 {
        return Ok(Vec::new());
    }
    let mut tasks = Vec::with_capacity(root_count);
    let mut ready_queue = VecDeque::with_capacity(root_count);
    for (root_index, (thread, args)) in threads.into_iter().zip(initial).enumerate() {
        tasks.push(TaskEntry {
            thread: Some(thread),
            slot: TaskSlot::Ready(args),
            owner: TaskOwner::Root(root_index),
        });
        ready_queue.push_back(root_index);
    }
    let mut sched = SchedulerState {
        lua,
        state,
        approver,
        call_entry,
        now,
        root_results: (0..root_count).map(|_| None).collect(),
        root_remaining: root_count,
        tasks,
        ready_queue,
        barriers: Vec::new(),
        pipeline_wrapper: None,
    };

    loop {
        while let Some(task_id) = sched.ready_queue.pop_front() {
            if sched.state.interrupt.load(Ordering::Relaxed) {
                return Err(DynamicWorkflowsError::Interrupted);
            }
            Box::pin(step_ready_task(&mut sched, task_id, join_set)).await?;
        }
        if sched.root_remaining == 0 {
            return Ok(sched
                .root_results
                .into_iter()
                .map(|entry| entry.unwrap_or(Value::Nil))
                .collect());
        }
        if sched.state.interrupt.load(Ordering::Relaxed) {
            return Err(DynamicWorkflowsError::Interrupted);
        }
        await_next_child(&mut sched, join_set).await?;
    }
}

async fn step_ready_task(
    sched: &mut SchedulerState<'_>,
    task_id: usize,
    join_set: &mut JoinSet<(usize, Result<ChildOutcome, DynamicWorkflowsError>)>,
) -> Result<(), DynamicWorkflowsError> {
    let Some(task) = sched.tasks.get_mut(task_id) else {
        return Ok(());
    };
    let args = match std::mem::replace(&mut task.slot, TaskSlot::WaitingChild) {
        TaskSlot::Ready(args) => args,
        other => {
            task.slot = other;
            return Ok(());
        }
    };
    let thread = task
        .thread
        .clone()
        .ok_or_else(|| DynamicWorkflowsError::Script {
            detail: t!(super::strings::SCHEDULER_THREAD_MISSING).to_string(),
        })?;
    let (status, yielded) = tokio::task::spawn_blocking(move || {
        let yielded = thread.resume::<Value>(mlua::MultiValue::from_vec(args));
        (thread.status(), yielded)
    })
    .await
    .map_err(script_error)?;
    let yielded = yielded.map_err(script_error)?;
    match status {
        ThreadStatus::Finished => finish_task(sched, task_id, yielded),
        ThreadStatus::Resumable => {
            Box::pin(handle_yielded_request(sched, task_id, yielded, join_set)).await
        }
        other => Err(DynamicWorkflowsError::Script {
            detail: t!(
                super::strings::SCHEDULER_UNEXPECTED_STATE,
                state = format!("{other:?}")
            )
            .to_string(),
        }),
    }
}

fn finish_task(
    sched: &mut SchedulerState<'_>,
    task_id: usize,
    yielded: Value,
) -> Result<(), DynamicWorkflowsError> {
    let Some(task) = sched.tasks.get_mut(task_id) else {
        return Ok(());
    };
    task.thread = None;
    task.slot = TaskSlot::Completed;
    match task.owner {
        TaskOwner::Root(root_index) => {
            if let Some(slot) = sched.root_results.get_mut(root_index) {
                *slot = Some(yielded);
            }
            sched.root_remaining -= 1;
        }
        TaskOwner::Barrier {
            barrier_id,
            slot_index,
        } => {
            if let Some(barrier) = sched.barriers.get_mut(barrier_id) {
                if let Some(slot) = barrier.results.get_mut(slot_index) {
                    *slot = Some(yielded);
                }
                barrier.remaining -= 1;
                if barrier.remaining == 0 {
                    let parent_task = barrier.parent_task;
                    let values: Vec<Value> = barrier
                        .results
                        .drain(..)
                        .map(|entry| entry.unwrap_or(Value::Nil))
                        .collect();
                    let table = sequence_table(sched.lua, values)?;
                    if let Some(parent) = sched.tasks.get_mut(parent_task) {
                        parent.slot = TaskSlot::Ready(vec![table]);
                    }
                    sched.ready_queue.push_back(parent_task);
                }
            }
        }
    }
    Ok(())
}

async fn handle_yielded_request(
    sched: &mut SchedulerState<'_>,
    task_id: usize,
    yielded: Value,
    join_set: &mut JoinSet<(usize, Result<ChildOutcome, DynamicWorkflowsError>)>,
) -> Result<(), DynamicWorkflowsError> {
    let request = yielded
        .as_table()
        .ok_or_else(|| DynamicWorkflowsError::Script {
            detail: t!(super::strings::SCHEDULER_REQUEST_NOT_TABLE).to_string(),
        })?;
    let kind: String = request.get("kind").map_err(script_error)?;
    match kind.as_str() {
        "agent" => Box::pin(handle_agent_request(sched, task_id, request, join_set)).await,
        "parallel" => handle_parallel_request(sched, task_id, request),
        "pipeline" => handle_pipeline_request(sched, task_id, request),
        other => Err(DynamicWorkflowsError::Script {
            detail: t!(super::strings::SCHEDULER_UNKNOWN_REQUEST, kind = other).to_string(),
        }),
    }
}

async fn handle_agent_request(
    sched: &mut SchedulerState<'_>,
    task_id: usize,
    request: &mlua::Table,
    join_set: &mut JoinSet<(usize, Result<ChildOutcome, DynamicWorkflowsError>)>,
) -> Result<(), DynamicWorkflowsError> {
    let options: Value = request.get("options").map_err(script_error)?;
    let options = from_lua(options).map_err(script_error)?;
    let prepared = prepare_child(
        sched.state,
        sched.approver,
        &options,
        sched.call_entry,
        sched.now,
    )
    .await;
    let outcome = match prepared {
        Ok(Prepared::Spawn(prepared)) => {
            let task_state = Arc::clone(sched.state);
            let call_entry = sched.call_entry;
            let now = sched.now;
            if let Some(task) = sched.tasks.get_mut(task_id) {
                task.slot = TaskSlot::WaitingChild;
            }
            join_set.spawn(async move {
                let outcome = execute_child(task_state, *prepared, call_entry, now).await;
                (task_id, outcome)
            });
            return Ok(());
        }
        Ok(Prepared::Replayed { report, value }) => ChildOutcome::Report { report, value },
        Err(NotStarted::Refused(report)) => {
            tokio::task::yield_now().await;
            ChildOutcome::Failure {
                status: TaskState::Failed,
                report,
            }
        }
        Err(NotStarted::Interrupted) => return Err(DynamicWorkflowsError::Interrupted),
    };
    continue_with_outcome(sched, task_id, outcome)
}

fn continue_with_outcome(
    sched: &mut SchedulerState<'_>,
    task_id: usize,
    outcome: ChildOutcome,
) -> Result<(), DynamicWorkflowsError> {
    let value = outcome_value(sched.lua, outcome).map_err(script_error)?;
    if let Some(task) = sched.tasks.get_mut(task_id) {
        task.slot = TaskSlot::Ready(vec![value]);
    }
    sched.ready_queue.push_back(task_id);
    Ok(())
}

fn handle_parallel_request(
    sched: &mut SchedulerState<'_>,
    task_id: usize,
    request: &mlua::Table,
) -> Result<(), DynamicWorkflowsError> {
    let thunks: mlua::Table = request.get("thunks").map_err(script_error)?;
    let mut children = Vec::new();
    for thunk in thunks.sequence_values::<Function>() {
        let thunk = thunk.map_err(script_error)?;
        let thread = sched.lua.create_thread(thunk).map_err(script_error)?;
        children.push((thread, Vec::new()));
    }
    enqueue_barrier_children(sched, task_id, children)
}

fn handle_pipeline_request(
    sched: &mut SchedulerState<'_>,
    task_id: usize,
    request: &mlua::Table,
) -> Result<(), DynamicWorkflowsError> {
    let items: mlua::Table = request.get("items").map_err(script_error)?;
    let stages: mlua::Table = request.get("stages").map_err(script_error)?;
    let wrapper = match &sched.pipeline_wrapper {
        Some(func) => func.clone(),
        None => {
            let func = sched
                .lua
                .load(PIPELINE_ITEM_CHUNK)
                .into_function()
                .map_err(script_error)?;
            sched.pipeline_wrapper = Some(func.clone());
            func
        }
    };
    let mut children = Vec::new();
    for (index, item) in items.sequence_values::<Value>().enumerate() {
        let item = item.map_err(script_error)?;
        let thread = sched
            .lua
            .create_thread(wrapper.clone())
            .map_err(script_error)?;
        children.push((
            thread,
            vec![
                Value::Table(stages.clone()),
                item,
                Value::Integer(index as i64 + 1),
            ],
        ));
    }
    enqueue_barrier_children(sched, task_id, children)
}

async fn await_next_child(
    sched: &mut SchedulerState<'_>,
    join_set: &mut JoinSet<(usize, Result<ChildOutcome, DynamicWorkflowsError>)>,
) -> Result<(), DynamicWorkflowsError> {
    tokio::select! {
        biased;
        _ = sched.state.cancel.cancelled() => {
            let children = sched.state.lock().children.clone();
            for child_id in children {
                sched.state.spawner.interrupt_child(&child_id);
            }
            Err(DynamicWorkflowsError::Interrupted)
        }
        completed = join_set.join_next() => {
            match completed {
                Some(Ok((task_id, Ok(outcome)))) => continue_with_outcome(sched, task_id, outcome),
                Some(Ok((_, Err(error)))) => Err(error),
                Some(Err(error)) => Err(DynamicWorkflowsError::Script {
                    detail: t!(super::strings::SCHEDULER_CHILD_FAILED, error = error.to_string()).to_string(),
                }),
                None => Err(DynamicWorkflowsError::Script {
                    detail: t!(super::strings::SCHEDULER_CHILD_LOST).to_string(),
                }),
            }
        }
    }
}

async fn drain_join_set(
    join_set: &mut JoinSet<(usize, Result<ChildOutcome, DynamicWorkflowsError>)>,
) {
    let drain = async { while join_set.join_next().await.is_some() {} };
    if tokio::time::timeout(std::time::Duration::from_secs(2), drain)
        .await
        .is_err()
    {
        join_set.abort_all();
        while join_set.join_next().await.is_some() {}
    }
}

fn enqueue_barrier_children(
    sched: &mut SchedulerState<'_>,
    parent_task: usize,
    children: Vec<(Thread, Vec<Value>)>,
) -> Result<(), DynamicWorkflowsError> {
    if children.is_empty() {
        let empty = sequence_table(sched.lua, Vec::new())?;
        if let Some(parent) = sched.tasks.get_mut(parent_task) {
            parent.slot = TaskSlot::Ready(vec![empty]);
        }
        sched.ready_queue.push_back(parent_task);
        return Ok(());
    }
    let count = children.len();
    let barrier_id = sched.barriers.len();
    sched.barriers.push(Barrier {
        parent_task,
        remaining: count,
        results: (0..count).map(|_| None).collect(),
    });
    if let Some(parent) = sched.tasks.get_mut(parent_task) {
        parent.slot = TaskSlot::WaitingBarrier;
    }
    for (slot_index, (thread, args)) in children.into_iter().enumerate() {
        let child_task_id = sched.tasks.len();
        sched.tasks.push(TaskEntry {
            thread: Some(thread),
            slot: TaskSlot::Ready(args),
            owner: TaskOwner::Barrier {
                barrier_id,
                slot_index,
            },
        });
        sched.ready_queue.push_back(child_task_id);
    }
    Ok(())
}

fn script_error(error: impl std::fmt::Display) -> DynamicWorkflowsError {
    DynamicWorkflowsError::Script {
        detail: error.to_string(),
    }
}

fn sequence_table(lua: &Lua, values: Vec<Value>) -> Result<Value, DynamicWorkflowsError> {
    let table = lua.create_table().map_err(script_error)?;
    for (index, value) in values.into_iter().enumerate() {
        table
            .raw_set(index as i64 + 1, value)
            .map_err(script_error)?;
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
