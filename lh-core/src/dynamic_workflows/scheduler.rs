use rust_i18n::t;
use std::{collections::VecDeque, sync::Arc};

use mlua::{Function, Lua, Thread, Value, thread::ThreadStatus};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::{
    agents::SpawnApprover, entry_tree::EntryOrdinal, lua::from_lua,
    session_events::DynamicWorkflowAgentState, store::TimestampMs,
};

use super::{
    agent_options,
    agent_queue::{AgentQueue, EndedAgent},
    child_execute::ChildOutcome,
    child_prepare::{AgentCall, NotStarted, Prepared, prepare_child},
    error::DynamicWorkflowsError,
    primitives::{RunState, outcome_value},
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
    position: String,
    requests: usize,
    replays: bool,
}

impl TaskEntry {
    fn new(thread: Thread, args: Vec<Value>, owner: TaskOwner, position: String) -> Self {
        Self {
            thread: Some(thread),
            slot: TaskSlot::Ready(args),
            owner,
            position,
            requests: 0,
            replays: true,
        }
    }

    fn next_request_position(&mut self) -> String {
        self.requests += 1;
        format!("{}{}", self.position, self.requests)
    }
}

struct Barrier {
    parent_task: usize,
    remaining: usize,
    results: Vec<Option<Value>>,
    replays: bool,
}

pub(super) struct DriveThreadsRequest<'a> {
    pub lua: &'a Lua,
    pub state: &'a Arc<RunState>,
    pub approver: &'a SpawnApprover<'a>,
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
    pub threads: Vec<Thread>,
    pub initial: Vec<Vec<Value>>,
    pub agent_stops: UnboundedReceiver<i64>,
}

pub(super) async fn drive_threads(
    request: DriveThreadsRequest<'_>,
) -> Result<Vec<Value>, DynamicWorkflowsError> {
    let mut queue = AgentQueue::new(request.state);
    let result = Box::pin(drive_threads_inner(request, &mut queue)).await;
    if result.is_err() {
        queue.interrupt_all().await;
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
    queue: &mut AgentQueue,
) -> Result<Vec<Value>, DynamicWorkflowsError> {
    let DriveThreadsRequest {
        lua,
        state,
        approver,
        call_entry,
        now,
        threads,
        initial,
        mut agent_stops,
    } = request;
    let root_count = threads.len();
    if root_count == 0 {
        return Ok(Vec::new());
    }
    let mut tasks = Vec::with_capacity(root_count);
    let mut ready_queue = VecDeque::with_capacity(root_count);
    for (root_index, (thread, args)) in threads.into_iter().zip(initial).enumerate() {
        let position = match root_count {
            1 => String::new(),
            _ => format!("{}.", root_index + 1),
        };
        tasks.push(TaskEntry::new(
            thread,
            args,
            TaskOwner::Root(root_index),
            position,
        ));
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
            if sched.state.cancel.is_cancelled() {
                return Err(DynamicWorkflowsError::Interrupted);
            }
            Box::pin(step_ready_task(&mut sched, task_id, queue)).await?;
            start_waiting_agents(&mut sched, queue).await?;
        }
        if sched.root_remaining == 0 {
            return Ok(sched
                .root_results
                .into_iter()
                .map(|entry| entry.unwrap_or(Value::Nil))
                .collect());
        }
        await_next_agent(&mut sched, queue, &mut agent_stops).await?;
        start_waiting_agents(&mut sched, queue).await?;
    }
}

async fn step_ready_task(
    sched: &mut SchedulerState<'_>,
    task_id: usize,
    queue: &mut AgentQueue,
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
            Box::pin(handle_yielded_request(sched, task_id, yielded, queue)).await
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
    let replays = task.replays;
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
                barrier.replays &= replays;
                barrier.remaining -= 1;
                if barrier.remaining == 0 {
                    let parent_task = barrier.parent_task;
                    let replays = barrier.replays;
                    let values: Vec<Value> = barrier
                        .results
                        .drain(..)
                        .map(|entry| entry.unwrap_or(Value::Nil))
                        .collect();
                    let table = sequence_table(sched.lua, values)?;
                    if let Some(parent) = sched.tasks.get_mut(parent_task) {
                        parent.slot = TaskSlot::Ready(vec![table]);
                        parent.replays = replays;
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
    queue: &mut AgentQueue,
) -> Result<(), DynamicWorkflowsError> {
    let request = yielded
        .as_table()
        .ok_or_else(|| DynamicWorkflowsError::Script {
            detail: t!(super::strings::SCHEDULER_REQUEST_NOT_TABLE).to_string(),
        })?;
    let kind: String = request.get("kind").map_err(script_error)?;
    match kind.as_str() {
        "agent" => Box::pin(handle_agent_request(sched, task_id, request, queue)).await,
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
    queue: &mut AgentQueue,
) -> Result<(), DynamicWorkflowsError> {
    let options: Value = request.get("options").map_err(script_error)?;
    let options = from_lua(options).map_err(script_error)?;
    let Some(task) = sched.tasks.get_mut(task_id) else {
        return Ok(());
    };
    let call = AgentCall {
        options: &options,
        position: task.next_request_position(),
        replays: &mut task.replays,
    };
    let prepared = prepare_child(
        sched.state,
        sched.approver,
        call,
        sched.call_entry,
        sched.now,
    )
    .await;
    let outcome = match prepared {
        Ok(Prepared::Spawn(prepared)) => return queue.add(task_id, prepared).await,
        Ok(Prepared::Replayed { report, value }) => ChildOutcome::Report { report, value },
        Err(NotStarted::Refused(report)) => {
            tokio::task::yield_now().await;
            ChildOutcome::Failure {
                label: agent_options::label(&options),
                state: DynamicWorkflowAgentState::Failed,
                report,
            }
        }
        Err(NotStarted::Interrupted) => return Err(DynamicWorkflowsError::Interrupted),
    };
    continue_with_outcome(sched, task_id, outcome)
}

async fn start_waiting_agents(
    sched: &mut SchedulerState<'_>,
    queue: &mut AgentQueue,
) -> Result<(), DynamicWorkflowsError> {
    for EndedAgent { task_id, outcome } in queue.start_waiting().await? {
        continue_with_outcome(sched, task_id, outcome)?;
    }
    Ok(())
}

fn continue_with_outcome(
    sched: &mut SchedulerState<'_>,
    task_id: usize,
    outcome: ChildOutcome,
) -> Result<(), DynamicWorkflowsError> {
    sched.state.keep_outcome(&outcome);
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

async fn await_next_agent(
    sched: &mut SchedulerState<'_>,
    queue: &mut AgentQueue,
    agent_stops: &mut UnboundedReceiver<i64>,
) -> Result<(), DynamicWorkflowsError> {
    if !sched.ready_queue.is_empty() {
        return Ok(());
    }
    let ended = tokio::select! {
        biased;
        _ = sched.state.cancel.cancelled() => return Err(DynamicWorkflowsError::Interrupted),
        Some(start_order) = agent_stops.recv() => queue.stop(start_order).await?,
        ended = queue.next_ended() => match ended {
            Some(ended) => Some(ended?),
            None => {
                return Err(DynamicWorkflowsError::Script {
                    detail: t!(super::strings::SCHEDULER_CHILD_LOST).to_string(),
                });
            }
        },
    };
    match ended {
        Some(EndedAgent { task_id, outcome }) => continue_with_outcome(sched, task_id, outcome),
        None => Ok(()),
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
    let (position, replays) = match sched.tasks.get_mut(parent_task) {
        Some(parent) => (parent.next_request_position(), parent.replays),
        None => return Ok(()),
    };
    let count = children.len();
    let barrier_id = sched.barriers.len();
    sched.barriers.push(Barrier {
        parent_task,
        remaining: count,
        results: (0..count).map(|_| None).collect(),
        replays,
    });
    if let Some(parent) = sched.tasks.get_mut(parent_task) {
        parent.slot = TaskSlot::WaitingBarrier;
    }
    for (slot_index, (thread, args)) in children.into_iter().enumerate() {
        let child_task_id = sched.tasks.len();
        let owner = TaskOwner::Barrier {
            barrier_id,
            slot_index,
        };
        let position = format!("{position}.{}.", slot_index + 1);
        sched.tasks.push(TaskEntry {
            replays,
            ..TaskEntry::new(thread, args, owner, position)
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
