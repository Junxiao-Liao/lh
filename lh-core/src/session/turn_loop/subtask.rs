//! The user-initiated subtask: `/subtask` runs a child foreground and records
//! its report as parent history before the next request. Mid-turn it parks
//! until the next completed interaction boundary, exactly like a manual
//! compaction; a detached run reports by notification instead.

use crate::{
    agents::{
        BackendName, BackendResolutionError, ChildSpawnOutcome, ChildSpawnRequest, ChildSpawner,
        ResolvedTarget, SpawnApprover, SubtaskReport, default_backend_name,
        external::SubagentsBackendKey, resolve_target, subtask_report_payload,
    },
    configuration::ConfigurationKey,
    entry_tree::{EntryKind, EntryOrdinal, text_payload},
    provider::ModelReference,
    session_events::{ChildSummary, SessionEvent},
    store::TimestampMs,
};

use super::{engine::SessionEngine, error::TurnLoopError};

/// A parked subtask waiting for the next completed interaction boundary.
pub struct SubtaskRequest {
    /// Optional target backend (`"lh"` or an external entry name); defaults to
    /// `subagents.backend` when omitted.
    pub backend: Option<String>,
    pub agent: String,
    pub task: String,
    pub label: Option<String>,
    pub model: Option<String>,
}

pub enum SubtaskOutcome {
    Pending,
    Recorded(SubtaskReport),
    Detached(ChildSummary),
    Refused(String),
}

pub(super) async fn run(
    engine: &SessionEngine,
    request: &SubtaskRequest,
    now: TimestampMs,
) -> Result<SubtaskOutcome, TurnLoopError> {
    let configuration = engine.configuration.get();
    let (backend_name, config_key) = match &request.backend {
        Some(text) => match BackendName::parse(text) {
            Some(name) => (name, None),
            None => {
                return Ok(SubtaskOutcome::Refused(
                    BackendResolutionError::InvalidBackend {
                        value: text.clone(),
                    }
                    .to_string(),
                ));
            }
        },
        None => (
            default_backend_name(&configuration),
            Some(SubagentsBackendKey::NAME),
        ),
    };
    let target = match resolve_target(
        &configuration,
        &backend_name,
        config_key,
        (!request.agent.is_empty()).then_some(request.agent.as_str()),
        None,
    ) {
        Ok(target) => target,
        Err(reason) => return Ok(SubtaskOutcome::Refused(reason)),
    };
    let Some(children) = &engine.children else {
        return Ok(SubtaskOutcome::Refused(
            "delegation is unavailable in this session".to_owned(),
        ));
    };
    let label = request
        .label
        .clone()
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| request.task.chars().take(100).collect());
    let requested = match &request.model {
        Some(model) => match ModelReference::parse(model) {
            Some(reference) => Some(reference),
            None => {
                return Ok(SubtaskOutcome::Refused(format!(
                    "invalid model reference {model}"
                )));
            }
        },
        None => None,
    };
    let call_entry = match engine
        .entry_tree
        .active_leaf()
        .await
        .map_err(TurnLoopError::EntryTree)?
    {
        Some(leaf) => leaf,
        None => {
            engine
                .entry_tree
                .append(
                    EntryKind::UserMessage,
                    &text_payload(&request.task).map_err(TurnLoopError::EntryTree)?,
                    now,
                )
                .await
                .map_err(TurnLoopError::EntryTree)?
                .ordinal
        }
    };
    let approver = SpawnApprover {
        approver: engine.approval.approver(),
        call_entry,
        now,
    };
    let (agent_name, model) = match target {
        ResolvedTarget::Lh(agent) => {
            let Some(factory) = &engine.provider_factory else {
                return Ok(SubtaskOutcome::Refused(
                    "delegation is unavailable in this session".to_owned(),
                ));
            };
            match approver
                .authorize(
                    &configuration,
                    agent,
                    requested.as_ref(),
                    &label,
                    factory.providers(),
                    &engine.catalog,
                )
                .await
            {
                Ok(model) => (agent.name.to_owned(), Some(model)),
                Err(failure) => return Ok(SubtaskOutcome::Refused(failure.to_string())),
            }
        }
        ResolvedTarget::External(entry) => match approver
            .authorize_external(&entry, requested.as_ref(), &label)
            .await
        {
            Ok(()) => (entry.name, None),
            Err(failure) => return Ok(SubtaskOutcome::Refused(failure.to_string())),
        },
    };
    let spawn = children
        .spawn(ChildSpawnRequest {
            backend: backend_name.as_str().to_owned(),
            agent: agent_name.clone(),
            task: request.task.clone(),
            label: label.clone(),
            model,
            background: false,
            notify_parent: true,
            child_id: None,
            call_entry,
            now,
        })
        .await;
    match spawn {
        Ok(ChildSpawnOutcome::Completed(result)) => {
            let report = SubtaskReport {
                child_id: result.summary.child_id.clone(),
                agent: agent_name,
                label,
                task: request.task.clone(),
                status: result.status,
                report: result.report,
                usage: result.usage,
                output_file: result.output_file,
            };
            record(engine, &report, now).await?;
            Ok(SubtaskOutcome::Recorded(report))
        }
        Ok(ChildSpawnOutcome::Running { summary, .. }) => Ok(SubtaskOutcome::Detached(summary)),
        Err(error) => Ok(SubtaskOutcome::Refused(error.to_string())),
    }
}

/// Runs the parked subtask at a completed interaction boundary; the recorded
/// report joins the next request. A refusal is reported as a live notice.
pub(super) async fn run_pending(
    engine: &SessionEngine,
    now: TimestampMs,
) -> Result<(), TurnLoopError> {
    let pending = engine
        .pending_subtask
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take();
    let Some(request) = pending else {
        return Ok(());
    };
    if let SubtaskOutcome::Refused(reason) = run(engine, &request, now).await? {
        engine.events.emit(SessionEvent::SystemNotice {
            message: reason,
        });
    }
    Ok(())
}

async fn record(
    engine: &SessionEngine,
    report: &SubtaskReport,
    now: TimestampMs,
) -> Result<EntryOrdinal, TurnLoopError> {
    let payload = subtask_report_payload(report)
        .map_err(|source| TurnLoopError::PayloadEncode { source })?;
    let entry = engine
        .entry_tree
        .append(EntryKind::SubtaskReport, &payload, now)
        .await
        .map_err(TurnLoopError::EntryTree)?;
    engine.events.emit(SessionEvent::SubtaskReportStored {
        ordinal: entry.ordinal,
        child_id: report.child_id.clone(),
        agent: report.agent.clone(),
        status: report.status,
        report: report.report.clone(),
    });
    Ok(entry.ordinal)
}

/// Parks a subtask while a turn runs.
pub(super) fn park(engine: &SessionEngine, request: SubtaskRequest) {
    *engine
        .pending_subtask
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(request);
}
