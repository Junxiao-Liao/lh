use crate::{
    agents::{
        ChildSpawnOutcome, ChildSpawnRequest, ChildSpawner, SpawnApprover, SubtaskReport,
        resolve_agent, subtask_report_payload,
    },
    entry_tree::{EntryKind, EntryOrdinal, text_payload},
    provider::ModelReference,
    session_events::{ChildSummary, SessionEvent},
    store::TimestampMs,
};
use rust_i18n::t;

use crate::session::turn_loop::{engine::SessionEngine, error::TurnLoopError};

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

pub(in crate::session::turn_loop) async fn run(
    engine: &SessionEngine,
    request: &SubtaskRequest,
    now: TimestampMs,
) -> Result<SubtaskOutcome, TurnLoopError> {
    let configuration = engine.configuration.get();
    let agent = match resolve_agent(
        (!request.agent.is_empty()).then_some(request.agent.as_str()),
        None,
    ) {
        Ok(agent) => agent,
        Err(reason) => return Ok(SubtaskOutcome::Refused(reason)),
    };
    let Some(children) = &engine.children else {
        return Ok(SubtaskOutcome::Refused(
            t!(crate::session::strings::DELEGATION_UNAVAILABLE).to_string(),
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
                return Ok(SubtaskOutcome::Refused(
                    t!(
                        crate::session::strings::INVALID_MODEL_REFERENCE,
                        model = model.as_str()
                    )
                    .to_string(),
                ));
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
        cancel: engine.interrupt_signal.token(),
        call_entry,
        now,
    };
    let Some(factory) = &engine.provider_factory else {
        return Ok(SubtaskOutcome::Refused(
            t!(crate::session::strings::DELEGATION_UNAVAILABLE).to_string(),
        ));
    };
    let model = match approver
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
        Ok(model) => model,
        Err(failure) => return Ok(SubtaskOutcome::Refused(failure.to_string())),
    };
    let agent_name = agent.name.to_owned();
    let spawn = children
        .spawn(ChildSpawnRequest {
            agent: agent_name.clone(),
            task: request.task.clone(),
            label: label.clone(),
            model,
            effort: None,
            background: false,
            notify_parent: true,
            cancel_scope: crate::agents::ChildCancelScope::CallerTurn,
            resuming: false,
            child_id: None,
            new_child_id: None,
            cancel: engine.interrupt_signal.token(),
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

pub(in crate::session::turn_loop) async fn run_pending(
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
        engine
            .events
            .emit(SessionEvent::SystemNotice { message: reason });
    }
    Ok(())
}

async fn record(
    engine: &SessionEngine,
    report: &SubtaskReport,
    now: TimestampMs,
) -> Result<EntryOrdinal, TurnLoopError> {
    let payload =
        subtask_report_payload(report).map_err(|source| TurnLoopError::PayloadEncode { source })?;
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

pub(in crate::session::turn_loop) fn park(engine: &SessionEngine, request: SubtaskRequest) {
    *engine
        .pending_subtask
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(request);
}
