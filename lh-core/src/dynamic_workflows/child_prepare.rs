use std::sync::Arc;

use rust_i18n::t;
use serde_json::Value as Json;

use crate::{
    agents::{
        BUILTIN_BACKEND, ChildCancelScope, ChildSpawnRequest, SpawnApprovalRequest, SpawnApprover,
        configured_effort_override, keys::SubagentsDefaultModelKey, resolve_with_default,
    },
    entry_tree::EntryOrdinal,
    provider::{ModelReference, ThinkingValue, keys::ModelKey},
    store::{SessionId, TimestampMs},
    tools::{Action, Decision, DynamicWorkflowFanoutAction},
};

use super::{
    error::DynamicWorkflowsError,
    keys::{DynamicWorkflowsDefaultEffortKey, DynamicWorkflowsDefaultModelKey},
    primitives::{FANOUT_ASK_THRESHOLD, RunState},
    replay::{self, ReplayDecision},
    schema,
    strings::BACKEND_REMOVED,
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
) -> Result<ParsedChildOptions<'a>, DynamicWorkflowsError> {
    if options.get("backend").is_some_and(|value| !value.is_null()) {
        return Err(DynamicWorkflowsError::Script {
            detail: t!(BACKEND_REMOVED).to_string(),
        });
    }
    let requested_agent = options
        .get("agent")
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_str()
                .filter(|agent| !agent.is_empty())
                .ok_or_else(|| DynamicWorkflowsError::Script {
                    detail: t!(super::strings::CHILD_AGENT_NONEMPTY).to_string(),
                })
        })
        .transpose()?;
    let prompt = options["prompt"]
        .as_str()
        .filter(|prompt| !prompt.is_empty())
        .ok_or_else(|| DynamicWorkflowsError::Script {
            detail: t!(super::strings::CHILD_PROMPT_REQUIRED).to_string(),
        })?;
    let label = options["label"]
        .as_str()
        .filter(|label| !label.is_empty())
        .map_or_else(|| prompt.chars().take(100).collect(), str::to_owned);
    let requested_model =
        match options.get("model").filter(|value| !value.is_null()) {
            Some(value) => Some(value.as_str().and_then(ModelReference::parse).ok_or_else(
                || DynamicWorkflowsError::Script {
                    detail: t!(super::strings::CHILD_MODEL_REFERENCE).to_string(),
                },
            )?),
            None => None,
        };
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
) -> Result<Prepared, DynamicWorkflowsError> {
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
        .map_err(|detail| DynamicWorkflowsError::Script { detail })?;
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
                task_label: &label,
                providers: &state.providers,
                catalog: &state.catalog,
            },
            resolved,
        )
        .await
        .map_err(|failure| DynamicWorkflowsError::Spawn {
            detail: failure.to_string(),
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
    if let Some(replayed) =
        try_replay_or_authorize_fanout(state, approver, &digest, schema.as_ref(), call_entry, now)
            .await?
    {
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

async fn try_replay_or_authorize_fanout(
    state: &Arc<RunState>,
    approver: &SpawnApprover<'_>,
    digest: &str,
    schema: Option<&Json>,
    call_entry: EntryOrdinal,
    now: TimestampMs,
) -> Result<Option<Prepared>, DynamicWorkflowsError> {
    let fanout = {
        let mut inner = state.lock();
        if inner.replay_valid {
            match replay::decide(&inner.replay, inner.start_order, digest) {
                ReplayDecision::Stored { report } => {
                    let value = schema.and_then(|_| schema::parse_object(&report).ok());
                    inner.start_order += 1;
                    return Ok(Some(Prepared::Replayed { report, value }));
                }
                ReplayDecision::Rerun => inner.replay_valid = false,
            }
        }
        (inner.spawned >= FANOUT_ASK_THRESHOLD && !inner.fanout_approved).then(|| inner.spawned + 1)
    };
    if let Some(child_count) = fanout {
        let action = Action::DynamicWorkflowFanout(DynamicWorkflowFanoutAction {
            name: state.run_name.clone(),
            child_count,
        });
        let decision = tokio::select! {
            biased;
            _ = state.cancel.cancelled() => return Err(DynamicWorkflowsError::Interrupted),
            decision = approver.approver.authorize(&action, call_entry, now, &state.cancel) => decision,
        };
        match decision {
            Decision::Allowed { .. } => state.lock().fanout_approved = true,
            Decision::Denied { reason } => {
                return Err(DynamicWorkflowsError::FanoutDenied { reason });
            }
        }
    }
    Ok(None)
}

fn reserve_child_slot(state: &Arc<RunState>) -> Result<(i64, SessionId), DynamicWorkflowsError> {
    let mut inner = state.lock();
    let start_order = inner.start_order;
    inner.start_order += 1;
    inner.spawned += 1;
    let child_id =
        SessionId::new(format!("c-{}", uuid::Uuid::new_v4().simple())).map_err(|error| {
            DynamicWorkflowsError::Script {
                detail: error.to_string(),
            }
        })?;
    inner.children.push(child_id.clone());
    Ok((start_order, child_id))
}
