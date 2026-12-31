use lh_core::api::dynamic_workflows::{
    DynamicWorkflowRunDetails, with_dynamic_workflow_description,
};

use crate::{
    app::{
        effect::Effect,
        state::{AppState, Overlay},
    },
    dynamic_workflows::{DynamicWorkflowFlow, DynamicWorkflowOutcome, RunAction},
    keymap::Action,
    subtask::{SubtaskFlow, SubtaskOutcome},
    terminal::Key,
    ui::TextScroll,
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
    mut flow: Box<DynamicWorkflowFlow>,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    let session = state.active_id.clone();
    let showed_run = flow.run.is_some();
    let effect = match flow.handle_key(key, action) {
        DynamicWorkflowOutcome::Close => return Vec::new(),
        DynamicWorkflowOutcome::Launch { file, arguments } => {
            return vec![Effect::RunDynamicWorkflow {
                session,
                name: file.name,
                path: file.path,
                origin: file.origin,
                arguments,
            }];
        }
        DynamicWorkflowOutcome::Stay => (showed_run && flow.run.is_none())
            .then_some(Effect::RefreshDynamicWorkflowRuns { session }),
        DynamicWorkflowOutcome::OpenRun(run_id) => {
            Some(Effect::OpenDynamicWorkflowRun { session, run_id })
        }
        DynamicWorkflowOutcome::Act(RunAction::ShowText) => {
            let run = flow.run.as_ref().map(|run| run.details.clone());
            state.push_overlay(Overlay::DynamicWorkflow(flow));
            if let Some(run) = run {
                state.push_overlay(Overlay::DynamicWorkflowText {
                    run: Box::new(run),
                    scroll: TextScroll::default(),
                });
            }
            return Vec::new();
        }
        DynamicWorkflowOutcome::Act(action) => flow
            .run
            .as_ref()
            .and_then(|run| run_effect(action, session, &run.details)),
    };
    state.push_overlay(Overlay::DynamicWorkflow(flow));
    effect.into_iter().collect()
}

fn run_effect(
    action: RunAction,
    session: String,
    run: &DynamicWorkflowRunDetails,
) -> Option<Effect> {
    let run_id = run.overview.run_id.clone();
    match action {
        RunAction::ShowText => None,
        RunAction::OpenAgent(id) => Some(Effect::OpenChildSession {
            id: id.as_str().to_owned(),
        }),
        RunAction::Stop => Some(Effect::StopDynamicWorkflow {
            session,
            run_id,
            agent: None,
        }),
        RunAction::StopAgent(start_order) => Some(Effect::StopDynamicWorkflow {
            session,
            run_id,
            agent: Some(start_order),
        }),
        RunAction::Resume => Some(Effect::ResumeDynamicWorkflow { session, run_id }),
        RunAction::Save { name, description } => Some(Effect::SaveDynamicWorkflowScript {
            name,
            script: with_dynamic_workflow_description(&run.script, &description),
        }),
    }
}

pub(super) fn handle_dynamic_workflow_text(
    state: &mut AppState,
    run: Box<DynamicWorkflowRunDetails>,
    mut scroll: TextScroll,
    key: Key,
    is_interrupt: bool,
) -> Vec<Effect> {
    if !is_interrupt && key != Key::Esc {
        scroll.handle_key(key);
        state.push_overlay(Overlay::DynamicWorkflowText { run, scroll });
    }
    Vec::new()
}
