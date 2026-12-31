use std::{collections::VecDeque, sync::MutexGuard};

use crate::{
    agents::{
        ChildSpawnOutcome, ChildSpawnRequest, ChildSpawner, SpawnApprovalRequest, SpawnApprover,
        SubtaskReport, resolve_agent, subtask_report_payload,
    },
    entry_tree::title_of_prompt,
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
    let Some(factory) = &engine.provider_factory else {
        return Ok(SubtaskOutcome::Refused(
            t!(crate::session::strings::DELEGATION_UNAVAILABLE).to_string(),
        ));
    };
    let label = request
        .label
        .clone()
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| title_of_prompt(&request.task));
    let requested = match parse_model_reference(request.model.as_deref()) {
        Ok(reference) => reference,
        Err(reason) => return Ok(SubtaskOutcome::Refused(reason)),
    };
    let call_entry = resolve_call_entry(engine, &request.task, now).await?;
    let approver = SpawnApprover {
        approver: engine.approval.approver(),
        cancel: engine.interrupt_signal.token(),
        call_entry,
        now,
    };
    let model = match approver
        .authorize(
            &SpawnApprovalRequest {
                configuration: &configuration,
                agent,
                task: &request.task,
                providers: factory.providers(),
            },
            requested.as_ref(),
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
            response_usages: None,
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

fn parse_model_reference(model: Option<&str>) -> Result<Option<ModelReference>, String> {
    let Some(model) = model else {
        return Ok(None);
    };
    ModelReference::parse(model).map(Some).ok_or_else(|| {
        t!(
            crate::session::strings::INVALID_MODEL_REFERENCE,
            model = model
        )
        .to_string()
    })
}

async fn resolve_call_entry(
    engine: &SessionEngine,
    task: &str,
    now: TimestampMs,
) -> Result<EntryOrdinal, TurnLoopError> {
    match engine
        .entry_tree
        .active_leaf()
        .await
        .map_err(TurnLoopError::EntryTree)?
    {
        Some(leaf) => Ok(leaf),
        None => Ok(engine
            .entry_tree
            .append(
                EntryKind::UserMessage,
                &text_payload(task).map_err(TurnLoopError::EntryTree)?,
                now,
            )
            .await
            .map_err(TurnLoopError::EntryTree)?
            .ordinal),
    }
}

pub(in crate::session::turn_loop) async fn run_waiting(
    engine: &SessionEngine,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<(), TurnLoopError> {
    while !engine.interrupt_signal.is_requested()
        && let Some(request) = next_waiting(engine)
    {
        if let SubtaskOutcome::Refused(reason) = Box::pin(run(engine, &request, now())).await? {
            engine
                .events
                .emit(SessionEvent::SystemNotice { message: reason });
        }
    }
    Ok(())
}

pub(in crate::session::turn_loop) fn next_waiting(
    engine: &SessionEngine,
) -> Option<SubtaskRequest> {
    waiting(engine).pop_front()
}

pub(in crate::session::turn_loop) fn wait_for_turn_end(
    engine: &SessionEngine,
    request: SubtaskRequest,
) {
    waiting(engine).push_back(request);
}

fn waiting(engine: &SessionEngine) -> MutexGuard<'_, VecDeque<SubtaskRequest>> {
    engine
        .waiting_subtasks
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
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
