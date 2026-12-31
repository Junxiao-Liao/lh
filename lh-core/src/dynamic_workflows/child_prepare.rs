use std::sync::Arc;

use rust_i18n::t;
use serde_json::Value as Json;

use crate::{
    agents::{
        BUILTIN_BACKEND, ChildCancelScope, ChildSpawnRequest, SpawnApprovalRequest, SpawnApprover,
        SpawnFailure, configured_effort_override, keys::SubagentsDefaultModelKey,
        resolve_with_default,
    },
    entry_tree::EntryOrdinal,
    entry_tree::title_of_prompt,
    provider::{ModelReference, ThinkingValue, keys::ModelKey},
    session_events::{
        DynamicWorkflowAgentState, DynamicWorkflowAgentSummary, DynamicWorkflowRunId,
    },
    store::{SessionId, TimestampMs},
    tools::tasks::current_timestamp,
};

use super::{
    keys::{DynamicWorkflowsDefaultEffortKey, DynamicWorkflowsDefaultModelKey},
    primitives::RunState,
    replay, schema,
    storage::DynamicWorkflowAgentRecord,
    strings::{
        BACKEND_REMOVED, CHILD_AGENT_NONEMPTY, CHILD_MODEL_REFERENCE, CHILD_PROMPT_REQUIRED,
    },
};

pub(super) struct SpawnPrepared {
    pub request: ChildSpawnRequest,
    pub child_id: SessionId,
    pub call_position: String,
    pub digest: String,
    pub start_order: i64,
    pub schema: Option<Json>,
    pub phase: Option<String>,
}

impl SpawnPrepared {
    pub(super) fn queued_record(
        &self,
        run_id: &DynamicWorkflowRunId,
    ) -> DynamicWorkflowAgentRecord {
        DynamicWorkflowAgentRecord {
            run_id: run_id.clone(),
            start_order: self.start_order,
            call_position: Some(self.call_position.clone()),
            prompt_digest: self.digest.clone(),
            child_session_id: self.child_id.clone(),
            agent: self.request.agent.clone(),
            model: Some(self.request.model.as_str().to_owned()),
            label: self.request.label.clone(),
            phase: self.phase.clone(),
            state: DynamicWorkflowAgentState::Queued,
            report: None,
            tokens: None,
            created_at: current_timestamp(),
            started_at: None,
            ended_at: None,
        }
    }

    pub(super) fn summary(
        &self,
        state: DynamicWorkflowAgentState,
        started: bool,
        tokens: Option<u64>,
    ) -> DynamicWorkflowAgentSummary {
        DynamicWorkflowAgentSummary {
            start_order: self.start_order,
            label: self.request.label.clone(),
            phase: self.phase.clone(),
            agent: self.request.agent.clone(),
            model: Some(self.request.model.as_str().to_owned()),
            child_session_id: started.then(|| self.child_id.clone()),
            state,
            tokens,
        }
    }
}

pub(super) struct AgentCall<'a> {
    pub options: &'a Json,
    pub position: String,
    pub replays: &'a mut bool,
}

pub(super) enum Prepared {
    Replayed { report: String, value: Option<Json> },
    Spawn(Box<SpawnPrepared>),
}

pub(super) enum NotStarted {
    Refused(String),
    Interrupted,
}

struct ParsedChildOptions<'a> {
    requested_agent: Option<&'a str>,
    prompt: &'a str,
    label: String,
    requested_model: Option<ModelReference>,
    schema: Option<Json>,
    phase: Option<String>,
}

fn parse_child_options<'a>(
    state: &RunState,
    options: &'a Json,
) -> Result<ParsedChildOptions<'a>, NotStarted> {
    let refused = |key: &str| NotStarted::Refused(t!(key).to_string());
    if options.get("backend").is_some_and(|value| !value.is_null()) {
        return Err(refused(BACKEND_REMOVED));
    }
    let requested_agent = options
        .get("agent")
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_str()
                .filter(|agent| !agent.is_empty())
                .ok_or_else(|| refused(CHILD_AGENT_NONEMPTY))
        })
        .transpose()?;
    let prompt = options["prompt"]
        .as_str()
        .filter(|prompt| !prompt.is_empty())
        .ok_or_else(|| refused(CHILD_PROMPT_REQUIRED))?;
    let label = options["label"]
        .as_str()
        .filter(|label| !label.is_empty())
        .map_or_else(|| title_of_prompt(prompt), str::to_owned);
    let requested_model = options
        .get("model")
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_str()
                .and_then(ModelReference::parse)
                .ok_or_else(|| refused(CHILD_MODEL_REFERENCE))
        })
        .transpose()?;
    let schema = options
        .get("schema")
        .filter(|value| value.is_object())
        .cloned();
    let phase = options["phase"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| state.lock().phase.clone());
    Ok(ParsedChildOptions {
        requested_agent,
        prompt,
        label,
        requested_model,
        schema,
        phase,
    })
}

pub(super) async fn prepare_child(
    state: &Arc<RunState>,
    approver: &SpawnApprover<'_>,
    call: AgentCall<'_>,
    call_entry: EntryOrdinal,
    now: TimestampMs,
) -> Result<Prepared, NotStarted> {
    let AgentCall {
        options,
        position,
        replays,
    } = call;
    let ParsedChildOptions {
        requested_agent,
        prompt,
        label,
        requested_model: requested,
        schema,
        phase,
    } = parse_child_options(state, options)?;
    let configuration = state.configuration.get();
    let agent = crate::agents::resolve_agent(requested_agent, Some("explore"))
        .map_err(NotStarted::Refused)?;
    let default_model = DynamicWorkflowsDefaultModelKey::resolve(&configuration)
        .or_else(|| SubagentsDefaultModelKey::resolve(&configuration))
        .or_else(|| ModelKey::resolve(&configuration));
    let resolved = resolve_with_default(
        &configuration,
        agent.name,
        requested.as_ref(),
        default_model,
    );
    let digest_with = |model: &ModelReference| {
        replay::prompt_digest(
            BUILTIN_BACKEND,
            agent.name,
            prompt,
            model.as_str(),
            schema.as_ref(),
        )
    };
    if *replays
        && let Some(model) = &resolved.model
        && let Some(replayed) = replay_agent(state, &position, &digest_with(model), schema.as_ref())
    {
        return Ok(replayed);
    }
    let model = match &resolved.model {
        Some(model) if state.budget_is_spent() => model.clone(),
        _ => {
            let request = SpawnApprovalRequest {
                configuration: &configuration,
                agent,
                task: prompt,
                providers: &state.providers,
            };
            approver
                .authorize_resolved(&request, resolved)
                .await
                .map_err(|failure| match failure {
                    SpawnFailure::Interrupted => NotStarted::Interrupted,
                    refusal => NotStarted::Refused(refusal.to_string()),
                })?
        }
    };
    let digest = digest_with(&model);
    let effort = DynamicWorkflowsDefaultEffortKey::resolve(&configuration)
        .or_else(|| configured_effort_override(&configuration, agent.name))
        .map(ThinkingValue::as_f64);
    let child_id = SessionId::new(format!("c-{}", uuid::Uuid::new_v4().simple()))
        .map_err(|error| NotStarted::Refused(error.to_string()))?;
    *replays = false;
    Ok(Prepared::Spawn(Box::new(SpawnPrepared {
        request: ChildSpawnRequest {
            agent: agent.name.to_owned(),
            task: prompt.to_owned(),
            label,
            model,
            effort,
            background: true,
            notify_parent: false,
            cancel_scope: ChildCancelScope::CallerTurn,
            resuming: false,
            child_id: None,
            new_child_id: Some(child_id.clone()),
            cancel: state.cancel.clone(),
            call_entry,
            now,
        },
        child_id,
        call_position: position,
        digest,
        start_order: state.take_start_order(),
        schema,
        phase,
    })))
}

fn replay_agent(
    state: &RunState,
    position: &str,
    digest: &str,
    schema: Option<&Json>,
) -> Option<Prepared> {
    let record = replay::take_stored_agent(&mut state.lock().earlier_agents, position, digest)?;
    state.announce_agent(record.summary());
    let report = record.report?;
    let value = schema.and_then(|_| schema::parse_object(&report).ok());
    Some(Prepared::Replayed { report, value })
}
