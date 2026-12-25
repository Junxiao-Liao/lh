use lh_core::api::session::{RequestKind, SessionEvent, ToolOutcome};
use rust_i18n::t;

use super::{
    effect::Effect,
    state::{AppState, SessionState, ToastKind},
};
use crate::transcript::ToolStatus;

pub(super) fn apply_session_event(
    state: &mut AppState,
    session: &str,
    event: SessionEvent,
) -> Vec<Effect> {
    let mut effects = Vec::new();
    let active_id = state.active_id.clone();
    let viewing_child = state.viewing_child();
    let Some(session_state) = state.sessions.get_mut(session) else {
        return effects;
    };
    match event {
        SessionEvent::TurnStarted => {
            session_state.running_turn = true;
        }
        SessionEvent::RequestCompleted {
            kind,
            usage,
            duration_ms,
        } => {
            if kind == RequestKind::Turn {
                session_state.record_request_usage(usage, duration_ms);
            }
        }
        SessionEvent::CompactionCompleted { .. } => {
            session_state
                .transcript
                .push_compaction_divider(t!("app.compacted").to_string());
        }
        SessionEvent::CompactionFailed { message } => {
            session_state.transcript.push_local_system(
                t!("app.compaction_failed", message = message.as_str()).to_string(),
            );
        }
        SessionEvent::AssistantTextDelta { delta } => {
            session_state.transcript.assistant_text_delta(&delta);
        }
        SessionEvent::AssistantThinkingDelta { delta } => {
            session_state.transcript.assistant_thinking_delta(&delta);
        }
        SessionEvent::ToolCallDelta { .. }
        | SessionEvent::ToolCallStarted { .. }
        | SessionEvent::ToolProgress { .. }
        | SessionEvent::ToolResultStored { .. } => {
            apply_tool_event(session_state, event);
        }
        SessionEvent::AssistantMessage { text, .. } => {
            session_state.transcript.commit_assistant_message(text);
        }
        SessionEvent::TurnBoundary { .. } => {}
        SessionEvent::PlanUpdated { entries } => {
            session_state.transcript.plan_updated(entries);
        }
        SessionEvent::MemoryRebuildFailed { message } => {
            session_state.transcript.push_local_system(
                t!("app.memory_rebuild_failed", message = message.as_str()).to_string(),
            );
        }
        SessionEvent::BackgroundTaskStarted { .. }
        | SessionEvent::BackgroundTaskUpdated { .. }
        | SessionEvent::BackgroundTaskCompleted { .. }
        | SessionEvent::BackgroundTaskStalled { .. } => {
            apply_background_event(state, session, event, &mut effects);
        }
        SessionEvent::SystemNotice { message } => {
            session_state.transcript.push_local_system(message);
        }
        SessionEvent::Diagnostic { source, message } => {
            session_state.transcript.push_local_system(
                t!(
                    "app.diagnostic",
                    source = source.as_str(),
                    message = message.as_str()
                )
                .to_string(),
            );
        }
        SessionEvent::ChildStarted { .. }
        | SessionEvent::ChildUpdated { .. }
        | SessionEvent::ChildCompleted { .. }
        | SessionEvent::SubtaskReportStored { .. }
        | SessionEvent::DynamicWorkflowStarted { .. }
        | SessionEvent::DynamicWorkflowUpdated { .. }
        | SessionEvent::DynamicWorkflowCompleted { .. }
        | SessionEvent::DeepResearchStarted { .. }
        | SessionEvent::DeepResearchUpdated { .. }
        | SessionEvent::DeepResearchCompleted { .. } => {
            apply_async_work_event(
                state,
                session,
                event,
                active_id,
                viewing_child,
                &mut effects,
            );
        }
    }
    effects
}

fn apply_tool_event(session_state: &mut SessionState, event: SessionEvent) {
    match event {
        SessionEvent::ToolCallStarted {
            call_id,
            tool_name,
            operation,
            ..
        } => {
            session_state
                .transcript
                .tool_started(&call_id, &tool_name, &operation);
        }
        SessionEvent::ToolProgress {
            call_id,
            output_tail,
        } => {
            session_state
                .transcript
                .tool_progress(&call_id, &output_tail);
        }
        SessionEvent::ToolResultStored {
            call_id,
            tool_name,
            outcome,
            bounded_output,
            output_file,
            duration_ms,
            ..
        } => {
            apply_tool_result(
                session_state,
                StoredToolResult {
                    call_id,
                    tool_name,
                    outcome,
                    bounded_output,
                    output_file,
                    duration_ms,
                },
            );
        }
        _ => {}
    }
}

struct StoredToolResult {
    call_id: String,
    tool_name: String,
    outcome: ToolOutcome,
    bounded_output: Option<String>,
    output_file: Option<String>,
    duration_ms: u64,
}

fn apply_tool_result(session_state: &mut SessionState, result: StoredToolResult) {
    if result.tool_name == "memory"
        && matches!(result.outcome, ToolOutcome::Completed)
        && let Some(notice) = &result.bounded_output
    {
        session_state.transcript.push_model_system(notice.clone());
    }
    session_state.transcript.tool_finished(
        &result.call_id,
        tool_status(result.outcome),
        result.duration_ms,
        result.bounded_output,
        result.output_file,
    );
}

fn apply_background_event(
    state: &mut AppState,
    session: &str,
    event: SessionEvent,
    effects: &mut Vec<Effect>,
) {
    let Some(session_state) = state.sessions.get_mut(session) else {
        return;
    };
    match event {
        SessionEvent::BackgroundTaskStarted { task }
        | SessionEvent::BackgroundTaskUpdated { task } => {
            upsert_task(&mut session_state.tasks, task);
            state.footer.clamp(footer_count(session_state));
        }
        SessionEvent::BackgroundTaskCompleted { task, notification } => {
            session_state
                .tasks
                .retain(|existing| existing.task_id != task.task_id);
            state.footer.clamp(footer_count(session_state));
            if !notification.is_empty() {
                session_state.transcript.push_model_system(notification);
            }
            effects.push(Effect::EnsureTurn {
                session: session.to_owned(),
            });
        }
        SessionEvent::BackgroundTaskStalled { notification, .. } => {
            session_state.transcript.push_model_system(notification);
            effects.push(Effect::EnsureTurn {
                session: session.to_owned(),
            });
        }
        _ => {}
    }
}

fn apply_async_work_event(
    state: &mut AppState,
    session: &str,
    event: SessionEvent,
    active_id: String,
    viewing_child: bool,
    effects: &mut Vec<Effect>,
) {
    let Some(session_state) = state.sessions.get_mut(session) else {
        return;
    };
    match event {
        SessionEvent::ChildStarted { child } | SessionEvent::ChildUpdated { child } => {
            let finished_viewing = child.child_id.as_str() == active_id
                && child.state != lh_core::api::session::TaskState::Running
                && viewing_child;
            upsert_child(&mut session_state.children, child);
            state.footer.clamp(footer_count(session_state));
            if finished_viewing {
                effects.push(Effect::OpenChildSession { id: active_id });
            }
        }
        SessionEvent::ChildCompleted {
            child,
            notification,
        } => {
            let viewing_completed = child.child_id.as_str() == active_id && viewing_child;
            match session_state
                .children
                .iter_mut()
                .find(|existing| existing.child_id == child.child_id)
            {
                Some(existing) => *existing = child.clone(),
                None => session_state.children.push(child.clone()),
            }
            state.footer.clamp(footer_count(session_state));
            if viewing_completed {
                effects.push(Effect::OpenChildSession { id: active_id });
            }
            if !notification.is_empty() {
                session_state.transcript.push_model_system(notification);
                effects.push(Effect::EnsureTurn {
                    session: session.to_owned(),
                });
            }
        }
        SessionEvent::SubtaskReportStored {
            agent,
            status,
            report,
            ..
        } => {
            session_state.transcript.push_model_system(
                t!(
                    "app.subtask_report",
                    agent = agent.as_str(),
                    status = status.as_str(),
                    report = report.as_str()
                )
                .to_string(),
            );
        }
        SessionEvent::DynamicWorkflowStarted { dynamic_workflow }
        | SessionEvent::DynamicWorkflowUpdated { dynamic_workflow } => {
            state.set_sticky_toast(
                t!(
                    "app.dynamic_workflow_progress",
                    name = dynamic_workflow.name.as_str(),
                    phase = dynamic_workflow.phase.as_deref().unwrap_or("")
                ),
                ToastKind::Info,
            );
        }
        SessionEvent::DynamicWorkflowCompleted { notification, .. } => {
            state.toast = None;
            if !notification.is_empty() {
                session_state.transcript.push_model_system(notification);
                effects.push(Effect::EnsureTurn {
                    session: session.to_owned(),
                });
            }
        }
        SessionEvent::DeepResearchStarted { deep_research }
        | SessionEvent::DeepResearchUpdated { deep_research } => {
            state.set_sticky_toast(
                t!(
                    "app.deep_research_progress",
                    run_id = deep_research.run_id.as_str(),
                    depth = deep_research.depth.as_str(),
                    phase = deep_research.phase.as_deref().unwrap_or(""),
                    spent = deep_research.tokens_spent,
                    budget = deep_research.token_budget
                ),
                ToastKind::Info,
            );
        }
        SessionEvent::DeepResearchCompleted { notification, .. } => {
            state.toast = None;
            if !notification.is_empty() {
                session_state.transcript.push_model_system(notification);
            }
        }
        _ => {}
    }
}

fn upsert_child(
    children: &mut Vec<lh_core::api::session::ChildSummary>,
    child: lh_core::api::session::ChildSummary,
) {
    if let Some(existing) = children
        .iter_mut()
        .find(|existing| existing.child_id == child.child_id)
    {
        *existing = child;
    } else {
        children.push(child);
    }
}

pub fn footer_count(session: &SessionState) -> usize {
    session.tasks.len() + session.children.len()
}

fn upsert_task(
    tasks: &mut Vec<lh_core::api::session::TaskSummary>,
    task: lh_core::api::session::TaskSummary,
) {
    if let Some(existing) = tasks
        .iter_mut()
        .find(|existing| existing.task_id == task.task_id)
    {
        *existing = task;
    } else {
        tasks.push(task);
    }
}

fn tool_status(outcome: ToolOutcome) -> ToolStatus {
    match outcome {
        ToolOutcome::Completed => ToolStatus::Completed,
        ToolOutcome::Running => ToolStatus::Background,
        ToolOutcome::Failed => ToolStatus::Failed,
        ToolOutcome::Rejected => ToolStatus::Rejected,
        ToolOutcome::Interrupted => ToolStatus::Interrupted,
        ToolOutcome::Unknown => ToolStatus::Unknown,
    }
}
