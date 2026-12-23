use rust_i18n::t;

use crate::{
    app::{
        effect::Effect,
        overlay_input,
        slash_command::{finish_skill_command, split_first_token},
        state::{AppState, EngineMessage, Overlay, ToastKind},
    },
    composer::MenuKind,
    selection::Selection,
};

pub(super) fn handle(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    match message {
        EngineMessage::Approval { request, answer } => {
            if answer.is_closed() {
                return Vec::new();
            }
            let view = crate::approval::ApprovalView::new(&request, &state.workspace_root);
            if matches!(state.active_overlay(), Some(Overlay::Approval { .. })) {
                state.pending_approvals.push_back((view, answer));
            } else {
                let opened_at_ms = crate::engine::now_ms().0.max(0) as u64;
                state.push_overlay(Overlay::Approval {
                    view,
                    answer,
                    scroll: 0,
                    opened_at_ms,
                });
            }
            Vec::new()
        }
        EngineMessage::Question { prompt, answer } => {
            if answer.is_closed() {
                return Vec::new();
            }
            let view = crate::question::QuestionView::new(&prompt);
            if matches!(state.active_overlay(), Some(Overlay::Question { .. })) {
                state.pending_questions.push_back((view, answer));
            } else {
                let opened_at_ms = crate::engine::now_ms().0.max(0) as u64;
                state.push_overlay(Overlay::Question {
                    view: Box::new(view),
                    answer,
                    opened_at_ms,
                });
            }
            Vec::new()
        }
        EngineMessage::TrustPrompt {
            name,
            summary,
            answer,
        } => {
            let mut selection = Selection::new(vec![
                t!("app.trust_allow").to_string(),
                t!("app.trust_deny").to_string(),
            ]);
            selection.move_down();
            state.push_overlay(Overlay::Trust {
                name,
                summary,
                answer,
                selection,
                scroll: 0,
            });
            Vec::new()
        }
        EngineMessage::AgentsLoaded {
            agents,
            direct_args,
        } => {
            if let Some(args) = direct_args
                && let Some((agent_name, task)) = split_first_token(&args)
                && !task.is_empty()
                && let Some(found) = agents
                    .iter()
                    .find(|entry| entry.name.eq_ignore_ascii_case(agent_name))
            {
                if !found.enabled {
                    state.set_toast(
                        t!("subtask.disabled", agent = found.name.as_str()),
                        ToastKind::Warning,
                    );
                    return Vec::new();
                }
                let session = state.active_id.clone();
                return vec![Effect::RunSubtask {
                    session,
                    agent: found.name.clone(),
                    task: task.to_owned(),
                }];
            }
            state.push_overlay(Overlay::Subtask(crate::subtask::SubtaskFlow::new(agents)));
            Vec::new()
        }
        EngineMessage::DynamicWorkflowsLoaded { files, direct_args } => {
            if let Some(args) = direct_args
                && let Some((name, rest)) = split_first_token(&args)
                && let Some(found) = files
                    .iter()
                    .find(|file| file.name.eq_ignore_ascii_case(name))
            {
                let session = state.active_id.clone();
                return vec![Effect::RunDynamicWorkflow {
                    session,
                    name: found.name.clone(),
                    path: found.path.clone(),
                    origin: found.origin,
                    arguments: rest.to_owned(),
                }];
            }
            state.push_overlay(Overlay::DynamicWorkflow(
                crate::dynamic_workflows::DynamicWorkflowFlow::new(files),
            ));
            Vec::new()
        }
        EngineMessage::SkillsLoaded(catalog) => {
            state.skills = catalog;
            if let Some(Overlay::Skills(view)) = state.overlay_stack.last_mut() {
                view.refresh(&state.skills);
            }
            let items = crate::skills::completion_items(&state.skills);
            for session in state.sessions.values_mut() {
                if let Some(menu) = session.menu.as_mut()
                    && menu.kind == MenuKind::Commands
                {
                    menu.replace_items(items.clone());
                }
            }
            Vec::new()
        }
        EngineMessage::SkillLoaded {
            session,
            name,
            args,
            typed,
            skill,
        } => finish_skill_command(state, &session, &name, &args, typed.as_deref(), skill),
        EngineMessage::SubtaskFinished { session, result } => {
            overlay_input::prune_closed_interactions(state);
            if let Some(session_state) = state.sessions.get_mut(&session) {
                session_state.active_slash_runs = session_state.active_slash_runs.saturating_sub(1);
            }
            match result.map(|outcome| *outcome) {
                Ok(lh_core::api::session::SubtaskOutcome::Pending) => {
                    state.set_toast(t!("app.subtask_pending"), ToastKind::Info);
                }
                Ok(lh_core::api::session::SubtaskOutcome::Recorded(_)) => {
                    state.set_toast(t!("app.subtask_done"), ToastKind::Success);
                }
                Ok(lh_core::api::session::SubtaskOutcome::Detached(child)) => {
                    state.set_toast(
                        t!("app.subtask_detached", child_id = child.child_id.as_str()),
                        ToastKind::Info,
                    );
                }
                Ok(lh_core::api::session::SubtaskOutcome::Refused(reason)) => {
                    state.set_toast(reason, ToastKind::Warning);
                }
                Err(error) => state.set_toast(error, ToastKind::Error),
            }
            Vec::new()
        }
        EngineMessage::DynamicWorkflowFinished { session, result } => {
            overlay_input::prune_closed_interactions(state);
            if let Some(session_state) = state.sessions.get_mut(&session) {
                session_state.active_slash_runs = session_state.active_slash_runs.saturating_sub(1);
                match result {
                    Ok(outcome) => {
                        session_state.transcript.push_local_system(
                            t!(
                                "app.dynamic_workflow_result",
                                name = outcome.run_id.as_str(),
                                state = outcome.state.as_str(),
                                result = outcome.result.as_deref().unwrap_or("")
                            )
                            .to_string(),
                        );
                        state.toast = None;
                    }
                    Err(error) => {
                        session_state.transcript.push_local_system(error);
                        state.toast = None;
                    }
                }
            }
            Vec::new()
        }
        EngineMessage::DeepResearchFinished { session, result } => {
            overlay_input::prune_closed_interactions(state);
            if let Some(session_state) = state.sessions.get_mut(&session) {
                session_state.active_slash_runs = session_state.active_slash_runs.saturating_sub(1);
                match result {
                    Ok(outcome) => {
                        let outcome = *outcome;
                        session_state.transcript.push_local_system(
                            t!(
                                "app.deep_research_result",
                                run_id = outcome.run_id.as_str(),
                                state = outcome.state.as_str(),
                                stop_reason = outcome.stop_reason.as_str(),
                                report = outcome.report_markdown.as_str()
                            )
                            .to_string(),
                        );
                        state.toast = None;
                    }
                    Err(error) => {
                        session_state.transcript.push_local_system(error);
                        state.toast = None;
                    }
                }
            }
            Vec::new()
        }
        _ => Vec::new(),
    }
}
