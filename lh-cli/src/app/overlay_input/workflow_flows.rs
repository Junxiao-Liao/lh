use crate::{
    app::{
        effect::Effect,
        state::{AppState, Overlay},
    },
    dynamic_workflows::{DynamicWorkflowFlow, DynamicWorkflowOutcome},
    keymap::Action,
    subtask::{SubtaskFlow, SubtaskOutcome},
    terminal::Key,
};

pub(super) fn handle_subtask(
    state: &mut AppState,
    mut flow: SubtaskFlow,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    match flow.handle_key(key, action) {
        SubtaskOutcome::Stay => {
            state.push_overlay(Overlay::Subtask(flow));
            Vec::new()
        }
        SubtaskOutcome::Launch { agent, task } => vec![Effect::RunSubtask {
            session: state.active_id.clone(),
            agent,
            task,
        }],
        SubtaskOutcome::Close => Vec::new(),
    }
}

pub(super) fn handle_dynamic_workflow(
    state: &mut AppState,
    mut flow: DynamicWorkflowFlow,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    match flow.handle_key(key, action) {
        DynamicWorkflowOutcome::Stay => {
            state.push_overlay(Overlay::DynamicWorkflow(flow));
            Vec::new()
        }
        DynamicWorkflowOutcome::Launch { file, arguments } => vec![Effect::RunDynamicWorkflow {
            session: state.active_id.clone(),
            name: file.name,
            path: file.path,
            origin: file.origin,
            arguments,
        }],
        DynamicWorkflowOutcome::Close => Vec::new(),
    }
}
