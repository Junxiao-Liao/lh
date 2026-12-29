use lh_core::api::session::{Goal, RequestKind, SessionEvent};
use rust_i18n::t;

use super::{
    effect::Effect,
    state::{AppState, SessionState, ToastKind},
};
use crate::transcript::{Block, subtask_report_block};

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
    if is_part_of_an_answer(&event) {
        session_state.next_try_ms = None;
    }
    match event {
        SessionEvent::TurnStarted => session_state.turn_started(crate::engine::now_ms()),
        SessionEvent::InputsDelivered { texts } => {
            texts
                .into_iter()
                .for_each(|text| session_state.prompt_delivered(text));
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
            session_state.transcript.push(Block::CompactionDivider);
            effects.push(Effect::MeasureContext {
                session: session.to_owned(),
            });
        }
        SessionEvent::CompactionFailed { message } => {
            session_state
                .transcript
                .push_error(t!("app.compaction_failed", message = message.as_str()).to_string());
        }
        SessionEvent::RequestPaused(pause) => {
            session_state.request_paused(pause, crate::engine::now_ms());
        }
        SessionEvent::AssistantAnswerRestarted => session_state.transcript.clear_streaming(),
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
        SessionEvent::TurnBoundary { .. } | SessionEvent::ContextUsed { .. } => {}
        SessionEvent::GoalUpdated { goal } => {
            session_state.active_goal = goal.filter(Goal::is_active);
        }
        SessionEvent::PlanUpdated { entries } => {
            session_state.transcript.plan_updated(entries);
        }
        SessionEvent::MemoryRebuildFailed { message } => {
            session_state.transcript.push_error(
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
            session_state.transcript.push_message(message);
        }
        SessionEvent::Diagnostic { source, message } => {
            session_state
                .transcript
                .push_message(t!("app.diagnostic", source = source, message = message).to_string());
        }
        SessionEvent::ChildStarted { .. }
        | SessionEvent::ChildUpdated { .. }
        | SessionEvent::ChildCompleted { .. }
        | SessionEvent::SubtaskReportStored { .. }
        | SessionEvent::DynamicWorkflowStarted { .. }
        | SessionEvent::DynamicWorkflowUpdated { .. }
        | SessionEvent::DynamicWorkflowCompleted { .. } => {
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

fn is_part_of_an_answer(event: &SessionEvent) -> bool {
    matches!(
        event,
        SessionEvent::AssistantTextDelta { .. }
            | SessionEvent::AssistantThinkingDelta { .. }
            | SessionEvent::ToolCallDelta { .. }
    )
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
            ..
        } => {
            session_state
                .transcript
                .tool_progress(&call_id, &output_tail);
        }
        SessionEvent::ToolResultStored {
            call_id,
            outcome,
            bounded_output,
            output_file,
            duration_ms,
            ..
        } => {
            session_state.transcript.tool_finished(
                &call_id,
                outcome,
                duration_ms,
                bounded_output,
                output_file,
            );
        }
        _ => {}
    }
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
        SessionEvent::BackgroundTaskCompleted { task, .. } => {
            session_state
                .tasks
                .retain(|existing| existing.task_id != task.task_id);
            state.footer.clamp(footer_count(session_state));
            effects.push(Effect::EnsureTurn {
                session: session.to_owned(),
            });
        }
        SessionEvent::BackgroundTaskStalled { .. } => {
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
            session_state
                .transcript
                .push(subtask_report_block(&agent, status, report));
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
                session_state.transcript.push_message(notification);
                effects.push(Effect::EnsureTurn {
                    session: session.to_owned(),
                });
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
