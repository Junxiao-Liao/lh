mod config;
mod flows;
mod login_ext;
mod onboarding;
mod pointer;
mod pointer_click;
mod pointer_targets;
mod prompt;
mod workflow_flows;

pub(crate) use onboarding::maybe_load_onboarding_step_models;
pub(crate) use pointer::{
    clamp_overlay_primary_scroll, handle_overlay_mouse, set_overlay_list_scroll,
    set_overlay_primary_scroll,
};
pub(crate) use pointer_click::handle_overlay_click;
pub(crate) use prompt::prune_closed_interactions;

use crate::{
    app::{
        effect::Effect,
        state::{AppState, Overlay},
    },
    composer::Editor,
    keymap::Action,
    models::handle_model_effort_paste,
    onboarding::{OnboardingStep, SetupFocus},
    question::handle_question_paste,
    terminal::Key,
};

pub(super) fn handle_overlay_paste(state: &mut AppState, text: &str) -> Vec<Effect> {
    let cleaned = text.replace("\r\n", "\n").replace('\r', "\n");
    let single_line = cleaned.replace('\n', " ");
    match state.active_overlay_mut() {
        Some(Overlay::Question { view, .. }) => handle_question_paste(view, text),
        Some(Overlay::Login(flow)) => flow.input(&cleaned.replace('\n', "")),
        Some(Overlay::ExtensionSetup(flow)) => flow.handle_paste(&cleaned),
        Some(Overlay::Config(surface)) => {
            if surface.edit.is_some() {
                surface.edit_input(&single_line);
            }
        }
        Some(Overlay::ModelEffort(picker)) => handle_model_effort_paste(picker, text),
        Some(Overlay::Onboarding(flow)) => {
            if flow.current == OnboardingStep::Model
                && matches!(flow.focus, SetupFocus::Content)
                && let Some(picker) = &mut flow.model_picker
            {
                handle_model_effort_paste(picker, text);
            }
        }
        Some(Overlay::SessionPicker(picker)) => {
            picker.search_editor.insert(&single_line);
            picker.sync_filter();
        }
        Some(Overlay::Tree(tree)) => {
            if !tree.search_active {
                tree.start_search();
            }
            tree.search_editor.insert(&single_line);
            tree.sync_search();
        }
        Some(Overlay::Plan(editor)) => editor.edit_input(&single_line),
        Some(Overlay::Subtask(flow)) => flow.input(&single_line),
        Some(Overlay::DynamicWorkflow(flow)) => flow.input(&single_line),
        Some(Overlay::DeepResearch(flow)) => flow.input(&single_line),
        _ => {}
    }
    Vec::new()
}

pub(super) fn active_overlay_editor_mut(overlay: &mut Overlay) -> Option<&mut Editor> {
    match overlay {
        Overlay::Question { view, .. } => view.active_editor_mut(),
        Overlay::Config(surface) => surface.active_editor_mut(),
        Overlay::Login(flow) => flow.active_editor_mut(),
        Overlay::ModelEffort(picker) => {
            if picker.numeric_mode {
                Some(&mut picker.effort_editor)
            } else {
                Some(&mut picker.search_editor)
            }
        }
        Overlay::Onboarding(flow) => {
            if flow.current == OnboardingStep::Model && matches!(flow.focus, SetupFocus::Content) {
                flow.model_picker.as_mut().map(|picker| {
                    if picker.numeric_mode {
                        &mut picker.effort_editor
                    } else {
                        &mut picker.search_editor
                    }
                })
            } else {
                None
            }
        }
        Overlay::SessionPicker(picker) => Some(&mut picker.search_editor),
        Overlay::Tree(tree) => tree.search_active.then_some(&mut tree.search_editor),
        Overlay::Plan(editor) => editor.active_editor_mut(),
        Overlay::Subtask(flow) => flow.active_editor_mut(),
        Overlay::DynamicWorkflow(flow) => flow.active_editor_mut(),
        Overlay::DeepResearch(flow) => flow.active_editor_mut(),
        _ => None,
    }
}

pub(super) fn handle_overlay(state: &mut AppState, key: Key) -> Vec<Effect> {
    let action = state.keymap.resolve(key);
    let is_interrupt = matches!(action, Some(Action::Interrupt));

    match state.pop_overlay() {
        Some(Overlay::Approval {
            view,
            answer,
            scroll,
            opened_at_ms,
        }) => prompt::handle_approval(state, view, answer, scroll, opened_at_ms, key),
        Some(Overlay::Question {
            view,
            answer,
            opened_at_ms,
        }) => prompt::handle_question(state, view, answer, opened_at_ms, key, action),
        Some(Overlay::Trust {
            name,
            summary,
            answer,
            selection,
            scroll,
        }) => prompt::handle_trust(
            state,
            prompt::TrustOverlay {
                name,
                summary,
                answer,
                selection,
                scroll,
            },
            key,
        ),
        Some(Overlay::Help { scroll }) => flows::handle_help(state, scroll, key, is_interrupt),
        Some(Overlay::Skills(view)) => flows::handle_skills(state, view, key, is_interrupt),
        Some(Overlay::Context {
            report,
            totals,
            scroll,
        }) => flows::handle_context(state, report, totals, scroll, key, is_interrupt),
        Some(Overlay::TaskOutput { task, scroll }) => {
            flows::handle_task_output(state, task, scroll, key, is_interrupt)
        }
        Some(Overlay::Btw(overlay)) => flows::handle_btw(state, overlay, key, is_interrupt),
        Some(Overlay::SessionPicker(picker)) => {
            flows::handle_session_picker(state, picker, key, action, is_interrupt)
        }
        Some(Overlay::ModelEffort(picker)) => {
            workflow_flows::handle_model_effort(state, picker, key, action, is_interrupt)
        }
        Some(Overlay::Tree(tree)) => flows::handle_tree(state, tree, key, action, is_interrupt),
        Some(Overlay::Subtask(flow)) => {
            workflow_flows::handle_subtask(state, flow, key, action, is_interrupt)
        }
        Some(Overlay::DynamicWorkflow(flow)) => {
            workflow_flows::handle_dynamic_workflow(state, flow, key, action, is_interrupt)
        }
        Some(Overlay::DeepResearch(flow)) => {
            workflow_flows::handle_deep_research(state, flow, key, action, is_interrupt)
        }
        Some(Overlay::Config(surface)) => {
            if is_interrupt {
                return Vec::new();
            }
            config::handle_config(state, *surface, key, action)
        }
        Some(Overlay::Login(flow)) => {
            if is_interrupt {
                return config::cancel_login_continuation(flow.continuation);
            }
            config::handle_login(state, flow, key, action)
        }
        Some(Overlay::ExtensionSetup(flow)) => {
            if is_interrupt {
                return Vec::new();
            }
            config::handle_extension_setup(state, *flow, key)
        }
        Some(Overlay::Onboarding(flow)) => {
            if is_interrupt {
                state.drop_suspended_onboarding();
                return Vec::new();
            }
            onboarding::handle_onboarding(state, *flow, key, action)
        }
        Some(Overlay::Plan(editor)) => {
            if is_interrupt {
                return Vec::new();
            }
            flows::handle_plan(state, *editor, key, action)
        }
        None => Vec::new(),
    }
}

pub(super) fn handle_inline_editor_key(
    editor: &mut Editor,
    key: Key,
    action: Option<Action>,
) -> bool {
    crate::composer::apply_editing_key(editor, key, action)
}
