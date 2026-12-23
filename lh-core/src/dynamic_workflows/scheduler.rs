use rust_i18n::t;
use std::{
    collections::VecDeque,
    sync::{Arc, atomic::Ordering},
};

use mlua::{Function, Lua, Thread, Value, thread::ThreadStatus};
use tokio::task::JoinSet;

use crate::{agents::SpawnApprover, entry_tree::EntryOrdinal, lua::from_lua, store::TimestampMs};

use super::{
    child_execute::{ChildOutcome, execute_child},
    child_prepare::{Prepared, prepare_child},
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
    let result = drive_threads_inner(request, &mut join_set).await;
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
    let mut root_results: Vec<Option<Value>> = (0..root_count).map(|_| None).collect();
    let mut root_remaining = root_count;
    let mut tasks: Vec<TaskEntry> = Vec::with_capacity(root_count);
    let mut ready_queue: VecDeque<usize> = VecDeque::with_capacity(root_count);
    for (root_index, (thread, args)) in threads.into_iter().zip(initial).enumerate() {
        tasks.push(TaskEntry {
            thread: Some(thread),
            slot: TaskSlot::Ready(args),
            owner: TaskOwner::Root(root_index),
        });
        ready_queue.push_back(root_index);
    }

    let mut barriers: Vec<Barrier> = Vec::new();
    let mut pipeline_wrapper: Option<Function> = None;

    loop {
        while let Some(task_id) = ready_queue.pop_front() {
            if state.interrupt.load(Ordering::Relaxed) {
                return Err(DynamicWorkflowsError::Interrupted);
            }
            let args = match std::mem::replace(&mut tasks[task_id].slot, TaskSlot::WaitingChild) {
                TaskSlot::Ready(args) => args,
                other => {
                    tasks[task_id].slot = other;
                    continue;
                }
            };
            let (status, yielded) = {
                let thread = tasks[task_id].thread.as_ref().ok_or_else(|| {
                    DynamicWorkflowsError::Script {
                        detail: t!(super::strings::SCHEDULER_THREAD_MISSING).to_string(),
                    }
                })?;
                let yielded: Value =
                    thread
                        .resume(mlua::MultiValue::from_vec(args))
                        .map_err(|error| DynamicWorkflowsError::Script {
                            detail: error.to_string(),
                        })?;
                (thread.status(), yielded)
            };
            match status {
                ThreadStatus::Finished => {
                    tasks[task_id].thread = None;
                    tasks[task_id].slot = TaskSlot::Completed;
                    match tasks[task_id].owner {
                        TaskOwner::Root(root_index) => {
                            root_results[root_index] = Some(yielded);
                            root_remaining -= 1;
                        }
                        TaskOwner::Barrier {
                            barrier_id,
                            slot_index,
                        } => {
                            let barrier = &mut barriers[barrier_id];
                            barrier.results[slot_index] = Some(yielded);
                            barrier.remaining -= 1;
                            if barrier.remaining == 0 {
                                let parent_task = barrier.parent_task;
                                let values: Vec<Value> = barrier
                                    .results
                                    .drain(..)
                                    .map(|entry| entry.unwrap_or(Value::Nil))
                                    .collect();
                                let table = sequence_table(lua, values)?;
                                tasks[parent_task].slot = TaskSlot::Ready(vec![table]);
                                ready_queue.push_back(parent_task);
                            }
                        }
                    }
                }
                ThreadStatus::Resumable => {
                    let request =
                        yielded
                            .as_table()
                            .ok_or_else(|| DynamicWorkflowsError::Script {
                                detail: t!(super::strings::SCHEDULER_REQUEST_NOT_TABLE).to_string(),
                            })?;
                    let kind: String =
                        request
                            .get("kind")
                            .map_err(|error| DynamicWorkflowsError::Script {
                                detail: error.to_string(),
                            })?;
                    match kind.as_str() {
                        "agent" => {
                            let options: Value = request.get("options").map_err(|error| {
                                DynamicWorkflowsError::Script {
                                    detail: error.to_string(),
                                }
                            })?;
                            let options = from_lua(options).map_err(|error| {
                                DynamicWorkflowsError::Script {
                                    detail: error.to_string(),
                                }
                            })?;
                            match prepare_child(state, approver, &options, call_entry, now).await? {
                                Prepared::Replayed { report, value } => {
                                    let value = report_value(lua, &report, value.as_ref())
                                        .map_err(|error| DynamicWorkflowsError::Script {
                                            detail: error.to_string(),
                                        })?;
                                    tasks[task_id].slot = TaskSlot::Ready(vec![value]);
                                    ready_queue.push_back(task_id);
                                }
                                Prepared::Spawn(prepared) => {
                                    let task_state = Arc::clone(state);
                                    tasks[task_id].slot = TaskSlot::WaitingChild;
                                    join_set.spawn(async move {
                                        let outcome =
                                            execute_child(task_state, *prepared, call_entry, now)
                                                .await;
                                        (task_id, outcome)
                                    });
                                }
                            }
                        }
                        "parallel" => {
                            let thunks: mlua::Table = request.get("thunks").map_err(|error| {
                                DynamicWorkflowsError::Script {
                                    detail: error.to_string(),
                                }
                            })?;
                            let mut children = Vec::new();
                            for thunk in thunks.sequence_values::<Function>() {
                                let thunk =
                                    thunk.map_err(|error| DynamicWorkflowsError::Script {
                                        detail: error.to_string(),
                                    })?;
                                let thread = lua.create_thread(thunk).map_err(|error| {
                                    DynamicWorkflowsError::Script {
                                        detail: error.to_string(),
                                    }
                                })?;
                                children.push((thread, Vec::new()));
                            }
                            enqueue_barrier_children(
                                lua,
                                task_id,
                                children,
                                &mut tasks,
                                &mut barriers,
                                &mut ready_queue,
                            )?;
                        }
                        "pipeline" => {
                            let items: mlua::Table = request.get("items").map_err(|error| {
                                DynamicWorkflowsError::Script {
                                    detail: error.to_string(),
                                }
                            })?;
                            let stages: mlua::Table = request.get("stages").map_err(|error| {
                                DynamicWorkflowsError::Script {
                                    detail: error.to_string(),
                                }
                            })?;
                            let wrapper = match &pipeline_wrapper {
                                Some(func) => func.clone(),
                                None => {
                                    let func = lua
                                        .load(PIPELINE_ITEM_CHUNK)
                                        .into_function()
                                        .map_err(|error| DynamicWorkflowsError::Script {
                                            detail: error.to_string(),
                                        })?;
                                    pipeline_wrapper = Some(func.clone());
                                    func
                                }
                            };
                            let mut children = Vec::new();
                            for (index, item) in items.sequence_values::<Value>().enumerate() {
                                let item = item.map_err(|error| DynamicWorkflowsError::Script {
                                    detail: error.to_string(),
                                })?;
                                let thread =
                                    lua.create_thread(wrapper.clone()).map_err(|error| {
                                        DynamicWorkflowsError::Script {
                                            detail: error.to_string(),
                                        }
                                    })?;
                                children.push((
                                    thread,
                                    vec![
                                        Value::Table(stages.clone()),
                                        item,
                                        Value::Integer(index as i64 + 1),
                                    ],
                                ));
                            }
                            enqueue_barrier_children(
                                lua,
                                task_id,
                                children,
                                &mut tasks,
                                &mut barriers,
                                &mut ready_queue,
                            )?;
                        }
                        other => {
                            return Err(DynamicWorkflowsError::Script {
                                detail: t!(super::strings::SCHEDULER_UNKNOWN_REQUEST, kind = other)
                                    .to_string(),
                            });
                        }
                    }
                }
                other => {
                    return Err(DynamicWorkflowsError::Script {
                        detail: t!(
                            super::strings::SCHEDULER_UNEXPECTED_STATE,
                            state = format!("{other:?}")
                        )
                        .to_string(),
                    });
                }
            }
        }

        if root_remaining == 0 {
            return Ok(root_results
                .into_iter()
                .map(|entry| entry.unwrap_or(Value::Nil))
                .collect());
        }

        if state.interrupt.load(Ordering::Relaxed) {
            return Err(DynamicWorkflowsError::Interrupted);
        }

        tokio::select! {
            biased;
            _ = state.cancel.cancelled() => {
                let children = state.lock().children.clone();
                for child_id in children {
                    state.spawner.interrupt_child(&child_id);
                }
                return Err(DynamicWorkflowsError::Interrupted);
            }
            completed = join_set.join_next() => {
                match completed {
                    Some(Ok((task_id, Ok(outcome)))) => {
                        let value = outcome_value(lua, outcome).map_err(|error| {
                            DynamicWorkflowsError::Script {
                                detail: error.to_string(),
                            }
                        })?;
                        tasks[task_id].slot = TaskSlot::Ready(vec![value]);
                        ready_queue.push_back(task_id);
                    }
                    Some(Ok((_, Err(error)))) => {
                        return Err(error);
                    }
                    Some(Err(error)) => {
                        return Err(DynamicWorkflowsError::Script {
                            detail: t!(super::strings::SCHEDULER_CHILD_FAILED, error = error.to_string()).to_string(),
                        });
                    }
                    None => {
                        return Err(DynamicWorkflowsError::Script {
                            detail: t!(super::strings::SCHEDULER_CHILD_LOST).to_string(),
                        });
                    }
                }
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
    lua: &Lua,
    parent_task: usize,
    children: Vec<(Thread, Vec<Value>)>,
    tasks: &mut Vec<TaskEntry>,
    barriers: &mut Vec<Barrier>,
    ready_queue: &mut VecDeque<usize>,
) -> Result<(), DynamicWorkflowsError> {
    if children.is_empty() {
        let empty = sequence_table(lua, Vec::new())?;
        tasks[parent_task].slot = TaskSlot::Ready(vec![empty]);
        ready_queue.push_back(parent_task);
        return Ok(());
    }
    let count = children.len();
    let barrier_id = barriers.len();
    barriers.push(Barrier {
        parent_task,
        remaining: count,
        results: (0..count).map(|_| None).collect(),
    });
    tasks[parent_task].slot = TaskSlot::WaitingBarrier;
    for (slot_index, (thread, args)) in children.into_iter().enumerate() {
        let child_task_id = tasks.len();
        tasks.push(TaskEntry {
            thread: Some(thread),
            slot: TaskSlot::Ready(args),
            owner: TaskOwner::Barrier {
                barrier_id,
                slot_index,
            },
        });
        ready_queue.push_back(child_task_id);
    }
    Ok(())
}

fn sequence_table(lua: &Lua, values: Vec<Value>) -> Result<Value, DynamicWorkflowsError> {
    let table = lua
        .create_table()
        .map_err(|error| DynamicWorkflowsError::Script {
            detail: error.to_string(),
        })?;
    for (index, value) in values.into_iter().enumerate() {
        table
            .raw_set(index as i64 + 1, value)
            .map_err(|error| DynamicWorkflowsError::Script {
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
