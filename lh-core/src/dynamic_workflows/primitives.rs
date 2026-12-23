use std::sync::{Arc, Mutex, MutexGuard, atomic::AtomicBool};

use mlua::{Lua, Value};
use tokio_util::sync::CancellationToken;

use crate::{
    agents::ChildSpawner,
    configuration::SharedConfiguration,
    dynamic_workflows::store::{DynamicWorkflowChildRecord, DynamicWorkflowStore},
    lua::{LuaError, to_lua},
    provider::{CatalogStore, ProviderSet},
    session_events::{
        DynamicWorkflowRunId, DynamicWorkflowRunState, DynamicWorkflowSummary, EventSink,
    },
};

pub(super) const PRELUDE: &str = include_str!("prelude.lua");
pub(super) const DYNAMIC_WORKFLOW_MEMORY_LIMIT: usize = 8 << 20;
pub(super) const DYNAMIC_WORKFLOW_INSTRUCTION_BUDGET: u64 = 10_000_000;
pub(super) const FANOUT_ASK_THRESHOLD: u64 = 10;
pub(super) const SCHEMA_RETRIES: usize = 5;

#[derive(Default)]
pub(super) struct RunInner {
    pub children: Vec<crate::store::SessionId>,
    pub start_order: i64,
    pub spawned: u64,
    pub spent_tokens: u64,
    pub phase: Option<String>,
    pub fanout_approved: bool,
    pub replay: Vec<DynamicWorkflowChildRecord>,
    pub replay_valid: bool,
}

pub(super) struct RunState {
    pub run_id: DynamicWorkflowRunId,
    pub run_name: String,
    pub store: DynamicWorkflowStore,
    pub spawner: Arc<dyn ChildSpawner>,
    pub configuration: SharedConfiguration,
    pub catalog: CatalogStore,
    pub providers: ProviderSet,
    pub events: Arc<dyn EventSink>,
    pub interrupt: Arc<AtomicBool>,
    pub cancel: CancellationToken,
    pub budget_tokens: Option<u64>,
    pub inner: Mutex<RunInner>,
}

impl RunState {
    pub(super) fn lock(&self) -> MutexGuard<'_, RunInner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(super) fn summary(&self, state: DynamicWorkflowRunState) -> DynamicWorkflowSummary {
        DynamicWorkflowSummary {
            run_id: self.run_id.clone(),
            name: self.run_name.clone(),
            state,
            phase: self.lock().phase.clone(),
        }
    }
}

pub(super) fn bind(lua: &Lua, state: Arc<RunState>) -> Result<(), LuaError> {
    let log_state = Arc::clone(&state);
    let log = lua.create_function(move |_, line: String| {
        log_state
            .events
            .emit(crate::session_events::SessionEvent::Diagnostic {
                source: format!("dynamic-workflow:{}", log_state.run_name),
                message: line,
            });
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

pub(super) fn report_value(
    lua: &Lua,
    report: &str,
    value: Option<&serde_json::Value>,
) -> Result<Value, LuaError> {
    match value {
        Some(value) => to_lua(lua, value),
        None => Ok(Value::String(lua.create_string(report)?)),
    }
}
