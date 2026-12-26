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
    store::{SessionId, TimestampMs},
};

use super::{
    keys::{DynamicWorkflowsDefaultEffortKey, DynamicWorkflowsDefaultModelKey},
    primitives::RunState,
    replay::{self, ReplayDecision},
    schema,
    strings::{
        BACKEND_REMOVED, CHILD_AGENT_NONEMPTY, CHILD_MODEL_REFERENCE, CHILD_PROMPT_REQUIRED,
    },
};

pub(super) struct SpawnPrepared {
    pub request: ChildSpawnRequest,
    pub digest: String,
    pub start_order: i64,
    pub label: String,
    pub schema: Option<Json>,
    pub phase: Option<String>,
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
    options: &Json,
    call_entry: EntryOrdinal,
    now: TimestampMs,
) -> Result<Prepared, NotStarted> {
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
    let model = approver
        .authorize_resolved(
            &SpawnApprovalRequest {
                configuration: &configuration,
                agent,
                task: prompt,
                providers: &state.providers,
            },
            resolved,
        )
        .await
        .map_err(|failure| match failure {
            SpawnFailure::Interrupted => NotStarted::Interrupted,
            refusal => NotStarted::Refused(refusal.to_string()),
        })?;
    let effort = DynamicWorkflowsDefaultEffortKey::resolve(&configuration)
        .or_else(|| configured_effort_override(&configuration, agent.name))
        .map(ThinkingValue::as_f64);
    let agent_name = agent.name.to_owned();
    let digest_model = model.as_str().to_owned();
    let digest = replay::prompt_digest(
        BUILTIN_BACKEND,
        &agent_name,
        prompt,
        &digest_model,
        schema.as_ref(),
    );
    if let Some(replayed) = replay_child(state, &digest, schema.as_ref()) {
        return Ok(replayed);
    }
    let (start_order, child_id) = reserve_child_slot(state)?;
    Ok(Prepared::Spawn(Box::new(SpawnPrepared {
        request: ChildSpawnRequest {
            agent: agent_name,
            task: prompt.to_owned(),
            label: label.clone(),
            model,
            effort,
            background: true,
            notify_parent: false,
            cancel_scope: ChildCancelScope::CallerTurn,
            resuming: false,
            child_id: None,
            new_child_id: Some(child_id),
            cancel: state.cancel.clone(),
            call_entry,
            now,
        },
        digest,
        start_order,
        label,
        schema,
        phase,
    })))
}

fn replay_child(state: &RunState, digest: &str, schema: Option<&Json>) -> Option<Prepared> {
    let mut inner = state.lock();
    if !inner.replay_valid {
        return None;
    }
    match replay::decide(&inner.replay, inner.start_order, digest) {
        ReplayDecision::Stored { report } => {
            let value = schema.and_then(|_| schema::parse_object(&report).ok());
            inner.start_order += 1;
            Some(Prepared::Replayed { report, value })
        }
        ReplayDecision::Rerun => {
            inner.replay_valid = false;
            None
        }
    }
}

fn reserve_child_slot(state: &RunState) -> Result<(i64, SessionId), NotStarted> {
    let child_id = SessionId::new(format!("c-{}", uuid::Uuid::new_v4().simple()))
        .map_err(|error| NotStarted::Refused(error.to_string()))?;
    let mut inner = state.lock();
    let start_order = inner.start_order;
    inner.start_order += 1;
    inner.children.push(child_id.clone());
    Ok((start_order, child_id))
}
