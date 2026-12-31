use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

use mlua::{Lua, Value};
use tokio_util::sync::CancellationToken;

use crate::{
    agents::ChildSpawner,
    configuration::SharedConfiguration,
    lua::{LuaError, to_lua},
    provider::{ProviderSet, Usage},
    session_events::{
        DynamicWorkflowAgentSummary, DynamicWorkflowRunId, DynamicWorkflowRunState,
        DynamicWorkflowSummary, EventSink, SessionEvent,
    },
    store::{SessionId, TimestampMs},
};

use super::{
    child_execute::ChildOutcome,
    storage::{DynamicWorkflowAgentRecord, DynamicWorkflowStore},
};

pub(super) const PRELUDE: &str = include_str!("prelude.lua");
pub(super) const DYNAMIC_WORKFLOW_INSTRUCTION_BUDGET: u64 = 10_000_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentFailure {
    pub label: String,
    pub reason: String,
}

#[derive(Default)]
pub(super) struct RunInner {
    pub next_start_order: i64,
    pub started_agents: usize,
    pub tokens_by_agent: HashMap<i64, u64>,
    pub phase: Option<String>,
    pub earlier_agents: Vec<DynamicWorkflowAgentRecord>,
    pub answered_calls: usize,
    pub failures: Vec<AgentFailure>,
}

impl RunInner {
    pub(super) fn spent_tokens(&self) -> u64 {
        self.tokens_by_agent.values().sum()
    }
}

pub(super) struct RunState {
    pub run_id: DynamicWorkflowRunId,
    pub run_name: String,
    pub store: DynamicWorkflowStore,
    pub spawner: Arc<dyn ChildSpawner>,
    pub configuration: SharedConfiguration,
    pub providers: ProviderSet,
    pub events: Arc<dyn EventSink>,
    pub cancel: CancellationToken,
    pub budget_tokens: Option<u64>,
    pub started_at: TimestampMs,
    pub inner: Mutex<RunInner>,
}

impl RunState {
    pub(super) fn lock(&self) -> MutexGuard<'_, RunInner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn summary(&self, state: DynamicWorkflowRunState) -> DynamicWorkflowSummary {
        let inner = self.lock();
        DynamicWorkflowSummary {
            run_id: self.run_id.clone(),
            name: self.run_name.clone(),
            state,
            phase: inner.phase.clone(),
            spent_tokens: inner.spent_tokens(),
            budget_tokens: self.budget_tokens,
            started_at: self.started_at,
        }
    }

    pub(super) fn announce_agent(&self, agent: DynamicWorkflowAgentSummary) {
        self.events.emit(SessionEvent::DynamicWorkflowAgentUpdated {
            dynamic_workflow: self.summary(DynamicWorkflowRunState::Running),
            agent: Box::new(agent),
        });
    }

    pub(super) fn take_start_order(&self) -> i64 {
        let mut inner = self.lock();
        let start_order = inner.next_start_order;
        inner.next_start_order += 1;
        start_order
    }

    pub(super) fn budget_is_spent(&self) -> bool {
        self.budget_tokens
            .is_some_and(|budget| self.lock().spent_tokens() >= budget)
    }

    pub(super) fn keep_outcome(&self, outcome: &ChildOutcome) {
        let mut inner = self.lock();
        inner.answered_calls += 1;
        if let ChildOutcome::Failure { label, report, .. } = outcome {
            inner.failures.push(AgentFailure {
                label: label.clone(),
                reason: report.clone(),
            });
        }
    }

    pub(super) async fn count_response(&self, start_order: i64, usage: Usage) {
        let tokens = {
            let mut inner = self.lock();
            let tokens = inner.tokens_by_agent.entry(start_order).or_default();
            *tokens += tokens_of(usage);
            *tokens
        };
        let _ = self
            .store
            .set_agent_tokens(&self.run_id, start_order, tokens)
            .await;
        self.events.emit(SessionEvent::DynamicWorkflowTokensSpent {
            dynamic_workflow: self.summary(DynamicWorkflowRunState::Running),
        });
    }

    pub(super) async fn recorded_tokens(&self, child_id: &SessionId) -> Option<u64> {
        recorded_tokens(self.spawner.as_ref(), child_id).await
    }
}

pub(super) async fn recorded_tokens(
    spawner: &dyn ChildSpawner,
    child_id: &SessionId,
) -> Option<u64> {
    spawner.recorded_usage(child_id).await.map(tokens_of)
}

pub(super) fn tokens_of(usage: Usage) -> u64 {
    usage.total_input() + usage.output
}

pub(super) fn bind(lua: &Lua, state: Arc<RunState>) -> Result<(), LuaError> {
    let log_state = Arc::clone(&state);
    let log = lua.create_function(move |_, line: String| {
        log_state.events.emit(SessionEvent::Diagnostic {
            source: format!("dynamic-workflow:{}", log_state.run_name),
            message: line,
        });
        Ok(true)
    })?;
    lua.globals().set("log", log)?;

    let phase_state = Arc::clone(&state);
    let phase = lua.create_function(move |_, name: String| {
        phase_state.lock().phase = Some(name);
        phase_state
            .events
            .emit(SessionEvent::DynamicWorkflowPhaseStarted {
                dynamic_workflow: phase_state.summary(DynamicWorkflowRunState::Running),
            });
        Ok(true)
    })?;
    lua.globals().set("phase", phase)?;

    let budget = lua.create_function(move |lua, ()| {
        let inner = state.lock();
        let table = lua.create_table()?;
        match state.budget_tokens {
            Some(total) => {
                table.raw_set("total", total as i64)?;
                table.raw_set(
                    "remaining",
                    total.saturating_sub(inner.spent_tokens()) as i64,
                )?;
            }
            None => {
                table.raw_set("total", Value::Nil)?;
                table.raw_set("remaining", Value::Nil)?;
            }
        }
        table.raw_set("spent", inner.spent_tokens() as i64)?;
        Ok(table)
    })?;
    lua.globals().set("budget", budget)?;
    Ok(())
}

pub(super) fn outcome_value(lua: &Lua, outcome: ChildOutcome) -> Result<Value, LuaError> {
    match outcome {
        ChildOutcome::Report {
            value: Some(value), ..
        } => to_lua(lua, &value),
        ChildOutcome::Report { report, .. } => Ok(Value::String(lua.create_string(report)?)),
        ChildOutcome::Failure { state, report, .. } => {
            let table = lua.create_table()?;
            table.raw_set("failure", true)?;
            table.raw_set("status", state.as_str())?;
            table.raw_set("report", report)?;
            Ok(Value::Table(table))
        }
    }
}
