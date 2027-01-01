use lh_core::api::{
    dynamic_workflows::{DynamicWorkflowAgentSummary, DynamicWorkflowSummary},
    session::SessionEvent,
};

use super::{
    effect::Effect,
    session_event::footer_count,
    state::{AppState, Overlay, SessionState},
};
use crate::dynamic_workflows::RunningWorkflow;

pub(super) fn apply_workflow_event(
    state: &mut AppState,
    session: &str,
    event: SessionEvent,
) -> Vec<Effect> {
    let shown_child = state.viewing_child().then(|| state.active_id.clone());
    let Some(session_state) = state.sessions.get_mut(session) else {
        return Vec::new();
    };
    let mut effects = Vec::new();
    let mut refreshes_screen = true;
    match event {
        SessionEvent::DynamicWorkflowStarted { dynamic_workflow }
        | SessionEvent::DynamicWorkflowPhaseStarted { dynamic_workflow } => {
            keep_running_workflow(session_state, dynamic_workflow, None);
        }
        SessionEvent::DynamicWorkflowAgentUpdated {
            dynamic_workflow,
            agent,
        } => {
            refreshes_screen = false;
            if let Some(child) = &agent.child_session_id {
                session_state
                    .workflow_agent_sessions
                    .insert(child.as_str().to_owned());
                let has_ended = !agent.state.is_active();
                if has_ended && shown_child.as_deref() == Some(child.as_str()) {
                    refreshes_screen = true;
                    effects.push(Effect::OpenChildSession {
                        id: child.as_str().to_owned(),
                    });
                }
            }
            keep_running_workflow(session_state, dynamic_workflow, Some(*agent));
        }
        SessionEvent::DynamicWorkflowTokensSpent { dynamic_workflow } => {
            refreshes_screen = false;
            keep_running_workflow(session_state, dynamic_workflow, None);
        }
        SessionEvent::DynamicWorkflowCompleted {
            dynamic_workflow, ..
        } => {
            session_state
                .running_workflows
                .retain(|run| run.summary.run_id != dynamic_workflow.run_id);
        }
        _ => {}
    }
    let dock_rows = footer_count(session_state);
    if state.active_id == session {
        state.footer.clamp(dock_rows);
    }
    if refreshes_screen && state.root_session_id() == session {
        effects.extend(refresh_workflow_screen(state));
    }
    effects
}

pub(super) fn refresh_workflow_screen(state: &AppState) -> Option<Effect> {
    let Some(Overlay::DynamicWorkflow(flow)) = state
        .active_overlay()
        .or_else(|| state.overlays_behind_child_view.last())
    else {
        return None;
    };
    let session = state.root_session_id().to_owned();
    Some(match &flow.run {
        Some(run) => Effect::RefreshDynamicWorkflowRun {
            session,
            run_id: run.details.overview.run_id.clone(),
        },
        None => Effect::RefreshDynamicWorkflowRuns { session },
    })
}

fn keep_running_workflow(
    session: &mut SessionState,
    summary: DynamicWorkflowSummary,
    agent: Option<DynamicWorkflowAgentSummary>,
) {
    let runs = &mut session.running_workflows;
    let is_same = |run: &RunningWorkflow| run.summary.run_id == summary.run_id;
    if !runs.iter().any(is_same) {
        runs.push(RunningWorkflow::new(summary.clone()));
    }
    let run = runs
        .iter_mut()
        .find(|run| run.summary.run_id == summary.run_id);
    if let Some(run) = run {
        run.summary = summary;
        agent.into_iter().for_each(|agent| run.update_agent(agent));
    }
}
