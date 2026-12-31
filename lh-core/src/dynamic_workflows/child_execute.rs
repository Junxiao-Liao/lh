use rust_i18n::t;
use std::{sync::Arc, time::Duration};

use serde_json::Value as Json;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio_util::sync::CancellationToken;

use crate::{
    agents::{ChildRunResult, ChildSpawnOutcome, ChildSpawnRequest},
    prompts::{prompt_text, render_template},
    provider::Usage,
    session_events::{DynamicWorkflowAgentState, TaskState},
    tools::tasks::current_timestamp,
};

use super::{
    child_prepare::SpawnPrepared,
    error::DynamicWorkflowsError,
    primitives::{RunState, tokens_of},
    schema,
    storage::AgentEndUpdate,
    strings::{CHILD_COMPLETION_LOST, SCHEMA_VALIDATION_FAILED, STOPPED_BY_USER},
};

const JSON_RETRY_PROMPT: &str = include_str!("../../prompts/structured_output/json_retry.md");
const SCHEMA_RETRIES: usize = 5;
const CANCEL_GRACE: Duration = Duration::from_secs(2);

pub(super) enum ChildOutcome {
    Report {
        report: String,
        value: Option<Json>,
    },
    Failure {
        label: String,
        state: DynamicWorkflowAgentState,
        report: String,
    },
}

pub(super) struct AgentEnd {
    state: DynamicWorkflowAgentState,
    report: String,
    tokens: Option<u64>,
}

impl AgentEnd {
    pub(super) fn new(state: DynamicWorkflowAgentState, report: String) -> Self {
        Self {
            state,
            report,
            tokens: None,
        }
    }

    fn failed(report: String) -> Self {
        Self::new(DynamicWorkflowAgentState::Failed, report)
    }

    pub(super) fn stopped() -> Self {
        Self::new(
            DynamicWorkflowAgentState::Stopped,
            t!(STOPPED_BY_USER).to_string(),
        )
    }
}

pub(super) async fn execute_child(
    state: Arc<RunState>,
    prepared: Box<SpawnPrepared>,
    stop: CancellationToken,
) -> Result<ChildOutcome, DynamicWorkflowsError> {
    let mut end = run_child(&state, &prepared, &stop).await;
    if end.tokens.is_none() {
        end.tokens = state.recorded_tokens(&prepared.child_id).await;
    }
    end_agent(&state, &prepared, true, end).await
}

pub(super) async fn end_agent(
    state: &RunState,
    prepared: &SpawnPrepared,
    started: bool,
    end: AgentEnd,
) -> Result<ChildOutcome, DynamicWorkflowsError> {
    let AgentEnd {
        state: agent_state,
        report,
        tokens,
    } = end;
    let tokens = {
        let mut inner = state.lock();
        if let Some(tokens) = tokens {
            inner.tokens_by_agent.insert(prepared.start_order, tokens);
        }
        inner.tokens_by_agent.get(&prepared.start_order).copied()
    };
    let interrupted = agent_state == DynamicWorkflowAgentState::Interrupted;
    state
        .store
        .end_agent(
            &state.run_id,
            prepared.start_order,
            AgentEndUpdate {
                state: agent_state,
                report: (!interrupted).then_some(report.as_str()),
                tokens,
                ended_at: current_timestamp(),
            },
        )
        .await?;
    state.announce_agent(prepared.summary(agent_state, started, tokens));
    match agent_state {
        DynamicWorkflowAgentState::Interrupted => Err(DynamicWorkflowsError::Interrupted),
        DynamicWorkflowAgentState::Completed => {
            let value = prepared
                .schema
                .as_ref()
                .and_then(|_| schema::parse_object(&report).ok());
            Ok(ChildOutcome::Report { report, value })
        }
        state => Ok(ChildOutcome::Failure {
            label: prepared.request.label.clone(),
            state,
            report,
        }),
    }
}

async fn run_child(
    state: &RunState,
    prepared: &SpawnPrepared,
    stop: &CancellationToken,
) -> AgentEnd {
    let (response_usages, mut usages) = unbounded_channel();
    let mut request = ChildSpawnRequest {
        cancel: stop.clone(),
        response_usages: Some(response_usages),
        ..prepared.request.clone()
    };
    let mut repairs = 0;
    loop {
        let attempt = run_attempt(state, prepared, request.clone(), &mut usages, stop).await;
        if attempt.state != DynamicWorkflowAgentState::Completed {
            return attempt;
        }
        let Some(compiled) = &prepared.schema else {
            return attempt;
        };
        let checked = schema::parse_object(&attempt.report)
            .and_then(|value| compiled.validate(&value).map(|()| value));
        let error = match checked {
            Ok(value) => {
                return AgentEnd {
                    report: serde_json::to_string(&value).unwrap_or(attempt.report),
                    ..attempt
                };
            }
            Err(error) => error,
        };
        if repairs == SCHEMA_RETRIES {
            return AgentEnd {
                state: DynamicWorkflowAgentState::Failed,
                report: t!(
                    SCHEMA_VALIDATION_FAILED,
                    output = attempt.report.as_str(),
                    retries = SCHEMA_RETRIES.to_string(),
                    error = error
                )
                .to_string(),
                ..attempt
            };
        }
        repairs += 1;
        request.task = render_template(
            prompt_text(JSON_RETRY_PROMPT),
            &[("subject", "reply"), ("detail", &error)],
        );
        request.resuming = true;
        request.child_id = Some(prepared.child_id.clone());
        request.new_child_id = None;
    }
}

async fn run_attempt(
    state: &RunState,
    prepared: &SpawnPrepared,
    request: ChildSpawnRequest,
    usages: &mut UnboundedReceiver<Usage>,
    stop: &CancellationToken,
) -> AgentEnd {
    let spawned = tokio::select! {
        biased;
        _ = stop.cancelled() => {
            state.spawner.interrupt_child(&prepared.child_id);
            return cancelled(state, None);
        }
        outcome = state.spawner.spawn(request) => outcome,
    };
    let completion = match spawned {
        Ok(ChildSpawnOutcome::Running { completion, .. }) => completion,
        Ok(ChildSpawnOutcome::Completed(result)) => return attempt_end(state, result),
        Err(error) => return AgentEnd::failed(error.to_string()),
    };
    let wait = completion.wait();
    tokio::pin!(wait);
    let result = loop {
        tokio::select! {
            biased;
            _ = stop.cancelled() => {
                state.spawner.interrupt_child(&prepared.child_id);
                let result = tokio::time::timeout(CANCEL_GRACE, &mut wait).await;
                return cancelled(state, result.ok().flatten().as_ref());
            }
            Some(usage) = usages.recv() => {
                state.count_response(prepared.start_order, usage).await;
            }
            result = &mut wait => break result,
        }
    };
    match result {
        Some(result) => attempt_end(state, result),
        None => AgentEnd::failed(t!(CHILD_COMPLETION_LOST).to_string()),
    }
}

fn attempt_end(state: &RunState, result: ChildRunResult) -> AgentEnd {
    let agent_state = match result.status {
        TaskState::Interrupted => return cancelled(state, Some(&result)),
        TaskState::Completed => DynamicWorkflowAgentState::Completed,
        _ => DynamicWorkflowAgentState::Failed,
    };
    AgentEnd {
        state: agent_state,
        tokens: reported_tokens(&result),
        report: result.full_report,
    }
}

fn cancelled(state: &RunState, result: Option<&ChildRunResult>) -> AgentEnd {
    let end = if state.cancel.is_cancelled() {
        AgentEnd::new(DynamicWorkflowAgentState::Interrupted, String::new())
    } else {
        AgentEnd::stopped()
    };
    AgentEnd {
        tokens: result.and_then(reported_tokens),
        ..end
    }
}

fn reported_tokens(result: &ChildRunResult) -> Option<u64> {
    result.usage.map(tokens_of)
}
