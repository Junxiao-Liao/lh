use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

use rust_i18n::t;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::{
    configuration::SharedConfiguration, session_events::DynamicWorkflowAgentState,
    tools::tasks::current_timestamp,
};

use super::{
    child_execute::{AgentEnd, ChildOutcome, end_agent, execute_child},
    child_prepare::SpawnPrepared,
    error::DynamicWorkflowsError,
    keys::max_concurrent_agents,
    primitives::RunState,
    strings::{AGENT_LIMIT, BUDGET_SPENT, SCHEDULER_CHILD_FAILED},
};

const MOST_STARTED_AGENTS: usize = 1000;
const MAX_BUDGET_REFUSALS: usize = 1000;

struct WaitingAgent {
    task_id: usize,
    prepared: Box<SpawnPrepared>,
}

pub(super) struct EndedAgent {
    pub task_id: usize,
    pub outcome: ChildOutcome,
}

struct RunningEnd {
    task_id: usize,
    start_order: i64,
    outcome: Result<ChildOutcome, DynamicWorkflowsError>,
}

pub(super) struct AgentQueue {
    state: Arc<RunState>,
    configuration: SharedConfiguration,
    waiting: VecDeque<WaitingAgent>,
    running: JoinSet<RunningEnd>,
    stops: HashMap<i64, CancellationToken>,
    budget_refusals: usize,
}

impl AgentQueue {
    pub(super) fn new(state: &Arc<RunState>) -> Self {
        Self {
            state: Arc::clone(state),
            configuration: state.configuration.clone(),
            waiting: VecDeque::new(),
            running: JoinSet::new(),
            stops: HashMap::new(),
            budget_refusals: 0,
        }
    }

    pub(super) async fn add(
        &mut self,
        task_id: usize,
        prepared: Box<SpawnPrepared>,
    ) -> Result<(), DynamicWorkflowsError> {
        let record = prepared.queued_record(&self.state.run_id);
        self.state.store.record_agent(&record).await?;
        self.state.announce_agent(record.summary());
        self.waiting.push_back(WaitingAgent { task_id, prepared });
        Ok(())
    }

    pub(super) async fn start_waiting(&mut self) -> Result<Vec<EndedAgent>, DynamicWorkflowsError> {
        let mut refused = Vec::new();
        while self.running.len() < max_concurrent_agents(&self.configuration.get()) {
            let Some(WaitingAgent { task_id, prepared }) = self.waiting.pop_front() else {
                break;
            };
            if self.state.budget_is_spent() {
                let outcome = self.refuse_over_budget(&prepared).await?;
                refused.push(EndedAgent { task_id, outcome });
            } else if self.state.lock().started_agents >= MOST_STARTED_AGENTS {
                if self.running.is_empty() {
                    return Err(DynamicWorkflowsError::Script {
                        detail: t!(AGENT_LIMIT, limit = MOST_STARTED_AGENTS).to_string(),
                    });
                }
                self.waiting.push_front(WaitingAgent { task_id, prepared });
                break;
            } else {
                self.start(task_id, prepared).await?;
            }
        }
        Ok(refused)
    }

    async fn refuse_over_budget(
        &mut self,
        prepared: &SpawnPrepared,
    ) -> Result<ChildOutcome, DynamicWorkflowsError> {
        let report = t!(
            BUDGET_SPENT,
            spent = self.state.lock().spent_tokens(),
            budget = self.state.budget_tokens.unwrap_or_default()
        )
        .to_string();
        self.budget_refusals += 1;
        if self.budget_refusals > MAX_BUDGET_REFUSALS {
            return Err(DynamicWorkflowsError::Script { detail: report });
        }
        let end = AgentEnd::new(DynamicWorkflowAgentState::BudgetSpent, report);
        end_agent(&self.state, prepared, false, end).await
    }

    async fn start(
        &mut self,
        task_id: usize,
        prepared: Box<SpawnPrepared>,
    ) -> Result<(), DynamicWorkflowsError> {
        let start_order = prepared.start_order;
        self.state
            .store
            .start_agent(&self.state.run_id, start_order, current_timestamp())
            .await?;
        self.state.lock().started_agents += 1;
        self.state
            .announce_agent(prepared.summary(DynamicWorkflowAgentState::Running, true, None));
        let stop = self.state.cancel.child_token();
        self.stops.insert(start_order, stop.clone());
        let state = Arc::clone(&self.state);
        self.running.spawn(async move {
            RunningEnd {
                task_id,
                start_order,
                outcome: execute_child(state, prepared, stop).await,
            }
        });
        Ok(())
    }

    pub(super) async fn next_ended(&mut self) -> Option<Result<EndedAgent, DynamicWorkflowsError>> {
        let ended = self.running.join_next().await?;
        Some(match ended {
            Ok(RunningEnd {
                task_id,
                start_order,
                outcome,
            }) => {
                self.stops.remove(&start_order);
                outcome.map(|outcome| EndedAgent { task_id, outcome })
            }
            Err(error) => Err(DynamicWorkflowsError::Script {
                detail: t!(SCHEDULER_CHILD_FAILED, error = error.to_string()).to_string(),
            }),
        })
    }

    pub(super) async fn stop(
        &mut self,
        start_order: i64,
    ) -> Result<Option<EndedAgent>, DynamicWorkflowsError> {
        if let Some(stop) = self.stops.get(&start_order) {
            stop.cancel();
            return Ok(None);
        }
        let Some(index) = self
            .waiting
            .iter()
            .position(|agent| agent.prepared.start_order == start_order)
        else {
            return Ok(None);
        };
        let Some(WaitingAgent { task_id, prepared }) = self.waiting.remove(index) else {
            return Ok(None);
        };
        let outcome = end_agent(&self.state, &prepared, false, AgentEnd::stopped()).await?;
        Ok(Some(EndedAgent { task_id, outcome }))
    }

    pub(super) async fn interrupt_all(&mut self) {
        self.state.cancel.cancel();
        let ended = async { while self.running.join_next().await.is_some() {} };
        if tokio::time::timeout(std::time::Duration::from_secs(2), ended)
            .await
            .is_err()
        {
            self.running.shutdown().await;
        }
    }
}
