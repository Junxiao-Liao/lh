use rust_i18n::t;

use crate::{
    app::{
        effect::Effect,
        slash_command::{finish_skill_command, split_first_token},
        state::{AppState, EngineMessage, Overlay, ToastKind},
    },
    approval::ApprovalView,
    composer::MenuKind,
    dynamic_workflows::DynamicWorkflowFlow,
    question::QuestionView,
    subtask::SubtaskFlow,
    user_requests::UserRequest,
};

pub(super) fn handle(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    match message {
        EngineMessage::Approval { request, answer } => {
            let view = ApprovalView::for_action(&request, &state.workspace_root, answer);
            open_request(state, UserRequest::Approval(Box::new(view)))
        }
        EngineMessage::TrustPrompt {
            name,
            summary,
            answer,
        } => {
            let view = ApprovalView::for_trust(&name, summary, answer);
            open_request(state, UserRequest::Approval(Box::new(view)))
        }
        EngineMessage::Question { prompt, answer } => {
            let view = Box::new(QuestionView::new(&prompt));
            open_request(
                state,
                UserRequest::Question {
                    view,
                    reply: answer,
                },
            )
        }
        EngineMessage::AgentsLoaded {
            agents,
            direct_args,
        } => agents_loaded(state, agents, direct_args),
        EngineMessage::DynamicWorkflowsLoaded { files, direct_args } => {
            dynamic_workflows_loaded(state, files, direct_args)
        }
        EngineMessage::SkillsLoaded(catalog) => skills_loaded(state, catalog),
        EngineMessage::SkillLoaded {
            session,
            name,
            args,
            typed,
            skill,
        } => finish_skill_command(state, &session, &name, &args, typed.as_deref(), skill),
        EngineMessage::SubtaskFinished { session, result } => {
            subtask_finished(state, &session, result)
        }
        EngineMessage::DynamicWorkflowFinished { session, result } => {
            dynamic_workflow_finished(state, &session, result)
        }
        EngineMessage::DeepResearchFinished { session, result } => {
            deep_research_finished(state, &session, result)
        }
        _ => Vec::new(),
    }
}

fn open_request(state: &mut AppState, request: UserRequest) -> Vec<Effect> {
    if !request.is_withdrawn() {
        state.footer.exit();
        state.user_requests.push(request, crate::engine::unix_ms());
    }
    Vec::new()
}

fn agents_loaded(
    state: &mut AppState,
    agents: Vec<lh_core::api::agents::CatalogEntry>,
    direct_args: Option<String>,
) -> Vec<Effect> {
    let mut flow = SubtaskFlow::new(agents);
    if let Some((name, task)) = direct_args.as_deref().and_then(split_first_token) {
        let agent = flow
            .agents
            .iter()
            .find(|agent| agent.name.eq_ignore_ascii_case(name))
            .cloned();
        match agent {
            None => flow.list.search_for(name),
            Some(agent) if !agent.enabled => {
                state.set_toast(
                    t!("subtask.disabled", agent = agent.name.as_str()),
                    ToastKind::Warning,
                );
                return Vec::new();
            }
            Some(agent) if task.is_empty() => flow.choose(&agent.name),
            Some(agent) => {
                return vec![Effect::RunSubtask {
                    session: state.active_id.clone(),
                    agent: agent.name,
                    task: task.to_owned(),
                }];
            }
        }
    }
    state.push_overlay(Overlay::Subtask(flow));
    Vec::new()
}

fn dynamic_workflows_loaded(
    state: &mut AppState,
    files: Vec<lh_core::api::dynamic_workflows::DynamicWorkflowFile>,
    direct_args: Option<String>,
) -> Vec<Effect> {
    let mut flow = DynamicWorkflowFlow::new(files);
    if let Some((name, arguments)) = direct_args.as_deref().and_then(split_first_token) {
        match flow
            .files
            .iter()
            .find(|file| file.name.eq_ignore_ascii_case(name))
        {
            Some(file) => {
                return vec![Effect::RunDynamicWorkflow {
                    session: state.active_id.clone(),
                    name: file.name.clone(),
                    path: file.path.clone(),
                    origin: file.origin,
                    arguments: arguments.to_owned(),
                }];
            }
            None => flow.list.search_for(name),
        }
    }
    state.push_overlay(Overlay::DynamicWorkflow(flow));
    Vec::new()
}

fn skills_loaded(state: &mut AppState, catalog: lh_core::api::skills::SkillCatalog) -> Vec<Effect> {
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

fn subtask_finished(
    state: &mut AppState,
    session: &str,
    result: Result<Box<lh_core::api::session::SubtaskOutcome>, String>,
) -> Vec<Effect> {
    if let Some(session_state) = state.sessions.get_mut(session) {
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

fn dynamic_workflow_finished(
    state: &mut AppState,
    session: &str,
    result: Result<lh_core::api::dynamic_workflows::DynamicWorkflowOutcome, String>,
) -> Vec<Effect> {
    if let Some(session_state) = state.sessions.get_mut(session) {
        session_state.active_slash_runs = session_state.active_slash_runs.saturating_sub(1);
        match result {
            Ok(outcome) => {
                session_state.transcript.push_message(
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
                session_state.transcript.push_error(error);
                state.toast = None;
            }
        }
    }
    Vec::new()
}

fn deep_research_finished(
    state: &mut AppState,
    session: &str,
    result: Result<Box<lh_core::api::deep_research::DeepResearchOutcome>, String>,
) -> Vec<Effect> {
    if let Some(session_state) = state.sessions.get_mut(session) {
        session_state.active_slash_runs = session_state.active_slash_runs.saturating_sub(1);
        match result {
            Ok(outcome) => {
                let outcome = *outcome;
                session_state.transcript.push_message(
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
                session_state.transcript.push_error(error);
                state.toast = None;
            }
        }
    }
    Vec::new()
}
