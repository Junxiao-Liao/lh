use std::sync::Arc;

use serde_json::Value as Json;

use crate::{
    agents::{
        ChildSpawnRequest, ResolvedTarget, SpawnApprover, configured_effort_override,
        keys::SubagentsDefaultModelKey, resolve_with_default,
    },
    entry_tree::EntryOrdinal,
    provider::{ModelReference, ThinkingValue, keys::ModelKey},
    store::TimestampMs,
    tools::{Action, Decision, WorkflowFanoutAction},
};

use super::{
    backend,
    error::WorkflowsError,
    keys::{WorkflowsDefaultEffortKey, WorkflowsDefaultModelKey},
    primitives::{FANOUT_ASK_THRESHOLD, RunState},
    replay::{self, ReplayDecision},
    schema,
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

pub(super) async fn prepare_child(
    state: &Arc<RunState>,
    approver: &SpawnApprover<'_>,
    options: &Json,
    call_entry: EntryOrdinal,
    now: TimestampMs,
) -> Result<Prepared, WorkflowsError> {
    let requested_agent = options
        .get("agent")
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_str()
                .filter(|agent| !agent.is_empty())
                .ok_or_else(|| WorkflowsError::Script {
                    detail: "agent must be a non-empty string".to_owned(),
                })
        })
        .transpose()?;
    let call_backend = options
        .get("backend")
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_str()
                .filter(|backend| !backend.is_empty())
                .ok_or_else(|| WorkflowsError::Script {
                    detail: "backend must be a non-empty string".to_owned(),
                })
        })
        .transpose()?;
    let prompt = options["prompt"]
        .as_str()
        .filter(|prompt| !prompt.is_empty())
        .ok_or_else(|| WorkflowsError::Script {
            detail: "agent requires a non-empty prompt".to_owned(),
        })?;
    let label = options["label"]
        .as_str()
        .filter(|label| !label.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| prompt.chars().take(100).collect());
    let requested = match options.get("model").filter(|value| !value.is_null()) {
        Some(value) => Some(
            value
                .as_str()
                .and_then(ModelReference::parse)
                .ok_or_else(|| WorkflowsError::Script {
                    detail: "model must be a provider/model reference".to_owned(),
                })?,
        ),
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
    let configuration = state.configuration.get();
    let (backend_name, target) = backend::resolve_child_target(
        &configuration,
        state.backend.as_deref(),
        call_backend,
        requested_agent,
    )
    .map_err(|detail| WorkflowsError::Script { detail })?;
    let (agent_name, model, effort, digest_model) = match target {
        ResolvedTarget::Lh(agent) => {
            let default_model = WorkflowsDefaultModelKey::resolve(&configuration)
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
                    &configuration,
                    agent,
                    resolved,
                    &label,
                    &state.providers,
                    &state.catalog,
                )
                .await
                .map_err(|failure| WorkflowsError::Spawn {
                    detail: failure.to_string(),
                })?;
            let effort = WorkflowsDefaultEffortKey::resolve(&configuration)
                .or_else(|| configured_effort_override(&configuration, agent.name))
                .map(ThinkingValue::as_f64);
            let digest_model = model.as_str().to_owned();
            (agent.name.to_owned(), Some(model), effort, digest_model)
        }
        ResolvedTarget::External(entry) => {
            approver
                .authorize_external(&entry, requested.as_ref(), &label)
                .await
                .map_err(|failure| WorkflowsError::Spawn {
                    detail: failure.to_string(),
                })?;
            (entry.name, None, None, entry.command)
        }
    };
    let digest = replay::prompt_digest(
        backend_name.as_str(),
        &agent_name,
        prompt,
        &digest_model,
        schema.as_ref(),
    );
    let fanout = {
        let mut inner = state.lock();
        if inner.replay_valid {
            match replay::decide(&inner.replay, inner.start_order, &digest) {
                ReplayDecision::Stored { report } => {
                    let value = schema
                        .as_ref()
                        .and_then(|_| schema::parse_object(&report).ok());
                    inner.start_order += 1;
                    return Ok(Prepared::Replayed { report, value });
                }
                ReplayDecision::Rerun => inner.replay_valid = false,
            }
        }
        (inner.spawned >= FANOUT_ASK_THRESHOLD && !inner.fanout_approved).then(|| inner.spawned + 1)
    };
    if let Some(child_count) = fanout {
        let action = Action::WorkflowFanout(WorkflowFanoutAction {
            name: state.run_name.clone(),
            child_count,
        });
        match approver
            .approver
            .authorize(&action, call_entry, now)
            .await
        {
            Decision::Allowed { .. } => state.lock().fanout_approved = true,
            Decision::Denied { reason } => {
                return Err(WorkflowsError::FanoutDenied { reason });
            }
        }
    }
    let start_order = {
        let mut inner = state.lock();
        let start_order = inner.start_order;
        inner.start_order += 1;
        inner.spawned += 1;
        start_order
    };
    Ok(Prepared::Spawn(Box::new(SpawnPrepared {
        request: ChildSpawnRequest {
            backend: backend_name.as_str().to_owned(),
            agent: agent_name,
            task: prompt.to_owned(),
            label: label.clone(),
            model,
            effort,
            background: true,
            notify_parent: false,
            child_id: None,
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
