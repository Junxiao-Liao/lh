//! The user-initiated subtask: `/subtask` runs a child foreground and records
//! its report as parent history before the next request. Mid-turn it parks
//! until the next completed interaction boundary, exactly like a manual
//! compaction; a detached run reports by notification instead.

use crate::{
    agents::{
        ChildSpawnOutcome, ChildSpawnRequest, ChildSpawner, DelegationBackend, SpawnApprover,
        SubtaskReport, builtin, resolve_backend, subtask_report_payload,
    },
    entry_tree::{EntryKind, EntryOrdinal, text_payload},
    provider::ModelReference,
    session_events::{ChildSummary, SessionEvent},
    store::TimestampMs,
};

use super::{engine::SessionEngine, error::TurnLoopError};

/// A parked subtask waiting for the next completed interaction boundary.
pub struct SubtaskRequest {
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
    let backend = resolve_backend(&configuration);
    let known = match &backend {
        DelegationBackend::Lh => builtin(&request.agent).is_some(),
        DelegationBackend::External(_) => backend.external_entry(&request.agent).is_some(),
    };
    if !known {
        return Ok(SubtaskOutcome::Refused(format!(
            "unknown agent {}",
            request.agent
        )));
    }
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
    let model = match &backend {
        DelegationBackend::Lh => {
            let Some(factory) = &engine.provider_factory else {
                return Ok(SubtaskOutcome::Refused(
                    "delegation is unavailable in this session".to_owned(),
                ));
            };
            let Some(agent) = builtin(&request.agent) else {
                return Ok(SubtaskOutcome::Refused(format!(
                    "unknown agent {}",
                    request.agent
                )));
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
                Ok(model) => Some(model),
                Err(failure) => return Ok(SubtaskOutcome::Refused(failure.to_string())),
            }
        }
        DelegationBackend::External(_) => {
            let Some(entry) = backend.external_entry(&request.agent) else {
                return Ok(SubtaskOutcome::Refused(format!(
                    "unknown agent {}",
                    request.agent
                )));
            };
            match approver
                .authorize_external(entry, requested.as_ref(), &label)
                .await
            {
                Ok(()) => None,
                Err(failure) => return Ok(SubtaskOutcome::Refused(failure.to_string())),
            }
        }
    };
    let spawn = children
        .spawn(ChildSpawnRequest {
            agent: request.agent.clone(),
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
                agent: request.agent.clone(),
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