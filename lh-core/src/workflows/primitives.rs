//! The shared run state and the host primitives bound over it: `phase` sets
//! the progress heading, `log` writes one diagnostic line, `budget` reads the
//! run-wide token budget. `agent`, `parallel` and `pipeline` are prelude
//! functions that yield requests to the scheduler.

use std::sync::{Arc, Mutex, MutexGuard, atomic::AtomicBool};

use mlua::{Lua, Value};

use crate::{
    agents::ChildSpawner,
    configuration::SharedConfiguration,
    lua::{LuaError, to_lua},
    provider::{CatalogStore, ProviderSet},
    session_events::{EventSink, WorkflowRunId, WorkflowRunState, WorkflowSummary},
    workflows::store::{WorkflowChildRecord, WorkflowStore},
};

pub const PRELUDE: &str = include_str!("prelude.lua");
pub const WORKFLOW_MEMORY_LIMIT: usize = 8 << 20;
pub const WORKFLOW_INSTRUCTION_BUDGET: u64 = 10_000_000;
/// Before the eleventh new child of a run, the gate asks the user.
pub const FANOUT_ASK_THRESHOLD: u64 = 10;
pub const SCHEMA_RETRIES: usize = 5;

/// The mutable facts of one run: child-start order for replay, the fan-out
/// count and approval, spent tokens and the current phase heading.
#[derive(Default)]
pub struct RunInner {
    pub children: Vec<crate::store::SessionId>,
    pub start_order: i64,
    pub spawned: u64,
    pub spent_tokens: u64,
    pub phase: Option<String>,
    pub fanout_approved: bool,
    pub replay: Vec<WorkflowChildRecord>,
    pub replay_valid: bool,
}

pub struct RunState {
    pub run_id: WorkflowRunId,
    pub run_name: String,
    pub store: WorkflowStore,
    pub spawner: Arc<dyn ChildSpawner>,
    pub configuration: SharedConfiguration,
    pub catalog: CatalogStore,
    pub providers: ProviderSet,
    pub events: Arc<dyn EventSink>,
    pub interrupt: Arc<AtomicBool>,
    pub backend: Option<String>,
    pub budget_tokens: Option<u64>,
    pub inner: Mutex<RunInner>,
}

impl RunState {
    pub fn lock(&self) -> MutexGuard<'_, RunInner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn summary(&self, state: WorkflowRunState) -> WorkflowSummary {
        WorkflowSummary {
            run_id: self.run_id.clone(),
            name: self.run_name.clone(),
            state,
            phase: self.lock().phase.clone(),
        }
    }
}

pub fn bind(lua: &Lua, state: Arc<RunState>) -> Result<(), LuaError> {
    let log_state = Arc::clone(&state);
    let log = lua.create_function(move |_, line: String| {
        eprintln!("[workflow {}] {line}", log_state.run_name);
        Ok(true)
    })?;
    lua.globals().set("log", log)?;

    let phase_state = Arc::clone(&state);
    let phase = lua.create_function(move |_, name: String| {
        phase_state.lock().phase = Some(name);
        Ok(true)
    })?;
    lua.globals().set("phase", phase)?;

    let budget = lua.create_function(move |lua, ()| {
        let inner = state.lock();
        let table = lua.create_table()?;
        match state.budget_tokens {
            Some(total) => {
                table.raw_set("total", total as i64)?;
                table.raw_set("remaining", total.saturating_sub(inner.spent_tokens) as i64)?;
            }
            None => {
                table.raw_set("total", Value::Nil)?;
                table.raw_set("remaining", Value::Nil)?;
            }
        }
        table.raw_set("spent", inner.spent_tokens as i64)?;
        Ok(table)
    })?;
    lua.globals().set("budget", budget)?;
    Ok(())
}

/// Converts a child report to the Lua value the script receives: a validated
/// object when a schema was given, otherwise the report string.
pub fn report_value(lua: &Lua, report: &str, value: Option<&serde_json::Value>) -> Result<Value, LuaError> {
    match value {
        Some(value) => to_lua(lua, value),
        None => Ok(Value::String(lua.create_string(report)?)),
    }
}