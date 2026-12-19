use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use mlua::{Function, Lua, Thread, Value, thread::ThreadStatus};
use tokio::task::{JoinHandle, JoinSet};
use tokio_util::sync::CancellationToken;

use crate::{agents::SpawnApprover, entry_tree::EntryOrdinal, lua::from_lua, store::TimestampMs};

use super::{
    child_execute::{ChildOutcome, execute_child},
    child_prepare::{Prepared, prepare_child},
    error::WorkflowsError,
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

struct InterruptBridge {
    token: CancellationToken,
    watcher: JoinHandle<()>,
}

impl InterruptBridge {
    fn spawn(interrupt: Arc<AtomicBool>) -> Self {
        let token = CancellationToken::new();
        let watcher_token = token.clone();
        let watcher = tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_millis(50));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                if interrupt.load(Ordering::Relaxed) {
                    watcher_token.cancel();
                    break;
                }
                tokio::select! {
                    _ = watcher_token.cancelled() => break,
                    _ = interval.tick() => {}
                }
            }
        });
        Self { token, watcher }
    }

    async fn cancelled(&self) {
        self.token.cancelled().await;
    }
}

impl Drop for InterruptBridge {
    fn drop(&mut self) {
        self.token.cancel();
        self.watcher.abort();
    }
}

pub async fn drive_threads(
    lua: &Lua,
    state: &Arc<RunState>,
    approver: &SpawnApprover<'_>,
    call_entry: EntryOrdinal,
    now: TimestampMs,
    threads: Vec<Thread>,
    initial: Vec<Vec<Value>>,
) -> Result<Vec<Value>, WorkflowsError> {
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
    let mut join_set: JoinSet<(usize, ChildOutcome)> = JoinSet::new();
    let interrupt_bridge = InterruptBridge::spawn(Arc::clone(&state.interrupt));
    let mut pipeline_wrapper: Option<Function> = None;

    loop {
        while let Some(task_id) = ready_queue.pop_front() {
            if state.interrupt.load(Ordering::Relaxed) {
                join_set.abort_all();
                return Err(WorkflowsError::Interrupted);
            }
            let args = match std::mem::replace(&mut tasks[task_id].slot, TaskSlot::WaitingChild) {
                TaskSlot::Ready(args) => args,
                other => {
                    tasks[task_id].slot = other;
                    continue;
                }
            };
            let (status, yielded) = {
                let thread =
                    tasks[task_id]
                        .thread
                        .as_ref()
                        .ok_or_else(|| WorkflowsError::Script {
                            detail: "scheduled thread missing".to_owned(),
                        })?;
                let yielded: Value =
                    thread
                        .resume(mlua::MultiValue::from_vec(args))
                        .map_err(|error| WorkflowsError::Script {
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
                    let request = yielded.as_table().ok_or_else(|| WorkflowsError::Script {
                        detail: "a yielded request must be a table".to_owned(),
                    })?;
                    let kind: String =
                        request
                            .get("kind")
                            .map_err(|error| WorkflowsError::Script {
                                detail: error.to_string(),
                            })?;
                    match kind.as_str() {
                        "agent" => {
                            let options: Value =
                                request
                                    .get("options")
                                    .map_err(|error| WorkflowsError::Script {
                                        detail: error.to_string(),
                                    })?;
                            let options =
                                from_lua(options).map_err(|error| WorkflowsError::Script {
                                    detail: error.to_string(),
                                })?;
                            match prepare_child(state, approver, &options, call_entry, now).await? {
                                Prepared::Replayed { report, value } => {
                                    let value = report_value(lua, &report, value.as_ref())
                                        .map_err(|error| WorkflowsError::Script {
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
                            let thunks: mlua::Table =
                                request
                                    .get("thunks")
                                    .map_err(|error| WorkflowsError::Script {
                                        detail: error.to_string(),
                                    })?;
                            let mut children = Vec::new();
                            for thunk in thunks.sequence_values::<Function>() {
                                let thunk = thunk.map_err(|error| WorkflowsError::Script {
                                    detail: error.to_string(),
                                })?;
                                let thread = lua.create_thread(thunk).map_err(|error| {
                                    WorkflowsError::Script {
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
                            let items: mlua::Table =
                                request
                                    .get("items")
                                    .map_err(|error| WorkflowsError::Script {
                                        detail: error.to_string(),
                                    })?;
                            let stages: mlua::Table =
                                request
                                    .get("stages")
                                    .map_err(|error| WorkflowsError::Script {
                                        detail: error.to_string(),
                                    })?;
                            let wrapper = match &pipeline_wrapper {
                                Some(func) => func.clone(),
                                None => {
                                    let func = lua
                                        .load(PIPELINE_ITEM_CHUNK)
                                        .into_function()
                                        .map_err(|error| WorkflowsError::Script {
                                            detail: error.to_string(),
                                        })?;
                                    pipeline_wrapper = Some(func.clone());
                                    func
                                }
                            };
                            let mut children = Vec::new();
                            for (index, item) in items.sequence_values::<Value>().enumerate() {
                                let item = item.map_err(|error| WorkflowsError::Script {
                                    detail: error.to_string(),
                                })?;
                                let thread =
                                    lua.create_thread(wrapper.clone()).map_err(|error| {
                                        WorkflowsError::Script {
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
                            join_set.abort_all();
                            return Err(WorkflowsError::Script {
                                detail: format!("unknown orchestration request {other}"),
                            });
                        }
                    }
                }
                other => {
                    join_set.abort_all();
                    return Err(WorkflowsError::Script {
                        detail: format!("script thread in unexpected state {other:?}"),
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
            join_set.abort_all();
            return Err(WorkflowsError::Interrupted);
        }

        tokio::select! {
            biased;
            _ = interrupt_bridge.cancelled() => {
                join_set.abort_all();
                return Err(WorkflowsError::Interrupted);
            }
            completed = join_set.join_next() => {
                match completed {
                    Some(Ok((task_id, outcome))) => {
                        let value = outcome_value(lua, outcome).map_err(|error| {
                            WorkflowsError::Script {
                                detail: error.to_string(),
                            }
                        })?;
                        tasks[task_id].slot = TaskSlot::Ready(vec![value]);
                        ready_queue.push_back(task_id);
                    }
                    Some(Err(error)) => {
                        join_set.abort_all();
                        return Err(WorkflowsError::Script {
                            detail: format!("a child task failed: {error}"),
                        });
                    }
                    None => {
                        return Err(WorkflowsError::Script {
                            detail: "a child task was lost".to_owned(),
                        });
                    }
                }
            }
        }
    }
}

fn enqueue_barrier_children(
    lua: &Lua,
    parent_task: usize,
    children: Vec<(Thread, Vec<Value>)>,
    tasks: &mut Vec<TaskEntry>,
    barriers: &mut Vec<Barrier>,
    ready_queue: &mut VecDeque<usize>,
) -> Result<(), WorkflowsError> {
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
