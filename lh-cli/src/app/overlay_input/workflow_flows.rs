use super::handle_inline_editor_key;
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

pub(super) fn handle_deep_research(
    state: &mut AppState,
    mut flow: crate::deep_research::DeepResearchFlow,
    key: Key,
    action: Option<Action>,
    is_interrupt: bool,
) -> Vec<Effect> {
    if is_interrupt {
        return Vec::new();
    }
    if matches!(key, Key::Esc) {
        if !matches!(
            flow.cancel(),
            crate::deep_research::DeepResearchFlowOutcome::Close
        ) {
            state.push_overlay(Overlay::DeepResearch(flow));
        }
        return Vec::new();
    }
    if let Some(editor) = flow.active_editor_mut()
        && handle_inline_editor_key(editor, key, action)
    {
        state.push_overlay(Overlay::DeepResearch(flow));
        return Vec::new();
    }
    match key {
        Key::Up => flow.move_up(),
        Key::Down => flow.move_down(),
        Key::Backspace => flow.backspace(),
        Key::Char(character) => flow.input(&character.to_string()),
        Key::Enter => {
            return match flow.confirm() {
                crate::deep_research::DeepResearchFlowOutcome::Launch { depth, question } => {
                    let session = state.active_id.clone();
                    let context_brief = state
                        .active_session()
                        .and_then(|s| s.transcript.last_assistant_text())
                        .map(str::to_owned);
                    vec![Effect::RunDeepResearch {
                        session,
                        launch: Box::new(lh_core::api::deep_research::DeepResearchLaunch {
                            resume: None,
                            question: Some(question),
                            depth: Some(depth),
                            context_brief,
                            parent_session_id: None,
                            parallel: None,
                            token_budget: None,
                            search_tools: None,
                            fetch_tools: None,
                        }),
                    }]
                }
                crate::deep_research::DeepResearchFlowOutcome::Close => Vec::new(),
                crate::deep_research::DeepResearchFlowOutcome::None => {
                    state.push_overlay(Overlay::DeepResearch(flow));
                    Vec::new()
                }
            };
        }
        _ => {}
    }
    state.push_overlay(Overlay::DeepResearch(flow));
    Vec::new()
}
