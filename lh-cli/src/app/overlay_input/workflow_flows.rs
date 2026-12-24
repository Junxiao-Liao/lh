use lh_core::api::{config::WriteScope, tools::ApprovalMode};
use rust_i18n::t;

use super::handle_inline_editor_key;
use crate::{
    app::{
        effect::Effect,
        state::{AppState, ConfigOpenTarget, Overlay, ToastKind},
        update::write_mode,
    },
    keymap::Action,
    models::{
        ModelEffortCommit, ModelEffortKeyOutcome, ModelSlot, PickerContinuation, format_effort,
        handle_model_effort_key,
    },
    terminal::Key,
};

#[cfg(feature = "bundled")]
fn is_bundled_variant() -> bool {
    true
}

#[cfg(not(feature = "bundled"))]
fn is_bundled_variant() -> bool {
    false
}

pub(super) fn handle_model_effort(
    state: &mut AppState,
    mut picker: Box<crate::models::ModelEffortPicker>,
    key: Key,
    action: Option<Action>,
    is_interrupt: bool,
) -> Vec<Effect> {
    if is_interrupt {
        return finish_picker_continuation(state, picker.continuation, false, None);
    }
    let scope = picker.scope;
    let continuation = picker.continuation.clone();
    match handle_model_effort_key(&mut picker, key, action) {
        ModelEffortKeyOutcome::Close => {
            finish_picker_continuation(state, continuation, false, None)
        }
        ModelEffortKeyOutcome::SkipAutoMode => {
            let next_after_auto = crate::modes::next(ApprovalMode::Auto, is_bundled_variant());
            vec![write_mode(state, next_after_auto)]
        }
        ModelEffortKeyOutcome::Commit(commit) => {
            apply_model_effort_commit(state, commit, scope, continuation)
        }
        ModelEffortKeyOutcome::Consumed => {
            state.push_overlay(Overlay::ModelEffort(picker));
            Vec::new()
        }
    }
}

pub(super) fn handle_subtask(
    state: &mut AppState,
    mut flow: crate::subtask::SubtaskFlow,
    key: Key,
    action: Option<Action>,
    is_interrupt: bool,
) -> Vec<Effect> {
    if is_interrupt {
        return Vec::new();
    }
    if matches!(key, Key::Esc) {
        if !matches!(flow.cancel(), crate::subtask::SubtaskOutcome::Close) {
            state.push_overlay(Overlay::Subtask(flow));
        }
        return Vec::new();
    }
    if let Some(editor) = flow.active_editor_mut()
        && handle_inline_editor_key(editor, key, action)
    {
        state.push_overlay(Overlay::Subtask(flow));
        return Vec::new();
    }
    match key {
        Key::Up => flow.move_up(),
        Key::Down => flow.move_down(),
        Key::PageUp => flow.move_page_up(),
        Key::PageDown => flow.move_page_down(),
        Key::Backspace => flow.backspace(),
        Key::Char(character) => flow.input(&character.to_string()),
        Key::Enter => {
            return match flow.confirm() {
                crate::subtask::SubtaskOutcome::Launch { agent, task } => {
                    let session = state.active_id.clone();
                    vec![Effect::RunSubtask {
                        session,
                        agent,
                        task,
                    }]
                }
                crate::subtask::SubtaskOutcome::Close => Vec::new(),
                crate::subtask::SubtaskOutcome::None => {
                    state.push_overlay(Overlay::Subtask(flow));
                    Vec::new()
                }
            };
        }
        _ => {}
    }
    state.push_overlay(Overlay::Subtask(flow));
    Vec::new()
}

pub(super) fn handle_dynamic_workflow(
    state: &mut AppState,
    mut flow: crate::dynamic_workflows::DynamicWorkflowFlow,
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
            crate::dynamic_workflows::DynamicWorkflowOutcome::Close
        ) {
            state.push_overlay(Overlay::DynamicWorkflow(flow));
        }
        return Vec::new();
    }
    if let Some(editor) = flow.active_editor_mut()
        && handle_inline_editor_key(editor, key, action)
    {
        state.push_overlay(Overlay::DynamicWorkflow(flow));
        return Vec::new();
    }
    match key {
        Key::Up => flow.move_up(),
        Key::Down => flow.move_down(),
        Key::PageUp => flow.move_page_up(),
        Key::PageDown => flow.move_page_down(),
        Key::Backspace => flow.backspace(),
        Key::Char(character) => flow.input(&character.to_string()),
        Key::Enter => {
            return match flow.confirm() {
                crate::dynamic_workflows::DynamicWorkflowOutcome::Launch { file, arguments } => {
                    let session = state.active_id.clone();
                    vec![Effect::RunDynamicWorkflow {
                        session,
                        name: file.name,
                        path: file.path,
                        origin: file.origin,
                        arguments,
                    }]
                }
                crate::dynamic_workflows::DynamicWorkflowOutcome::Close => Vec::new(),
                crate::dynamic_workflows::DynamicWorkflowOutcome::None => {
                    state.push_overlay(Overlay::DynamicWorkflow(flow));
                    Vec::new()
                }
            };
        }
        _ => {}
    }
    state.push_overlay(Overlay::DynamicWorkflow(flow));
    Vec::new()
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

fn apply_model_effort_commit(
    state: &mut AppState,
    commit: ModelEffortCommit,
    scope: WriteScope,
    continuation: PickerContinuation,
) -> Vec<Effect> {
    let mut effects = Vec::new();
    match commit {
        ModelEffortCommit::Inherit { slot } => {
            let msg = t!(
                crate::models::strings::INHERIT_RESTORED,
                slot = slot.label()
            )
            .to_string();
            state.set_toast(msg.clone(), ToastKind::Success);
            effects.push(Effect::ResetSettingMany {
                keys: vec![slot.model_key().to_owned(), slot.effort_key().to_owned()],
                scope,
            });
            effects.extend(finish_picker_continuation(
                state,
                continuation,
                true,
                Some(msg),
            ));
        }
        ModelEffortCommit::Set {
            slot,
            model,
            effort,
            effort_label,
        } => {
            let effort_val = format_effort(effort);
            let msg = t!(
                crate::models::strings::SLOT_SET,
                slot = slot.label(),
                model = model,
                effort = effort_label,
                scope = scope.as_str()
            )
            .to_string();
            state.set_toast(msg.clone(), ToastKind::Success);
            if slot == ModelSlot::Primary {
                let session = state.active_id.clone();
                effects.push(Effect::SetModel {
                    session,
                    reference: model,
                    scope,
                });
                effects.push(Effect::WriteSetting {
                    key: slot.effort_key().to_owned(),
                    value: effort_val,
                    scope,
                });
            } else {
                if slot == ModelSlot::Reviewer {
                    state.reviewer_model_configured = true;
                }
                effects.push(Effect::WriteSettingMany {
                    entries: vec![
                        (slot.model_key().to_owned(), model),
                        (slot.effort_key().to_owned(), effort_val),
                    ],
                    scope,
                });
            }
            effects.extend(finish_picker_continuation(
                state,
                continuation,
                true,
                Some(msg),
            ));
        }
    }
    effects
}

fn finish_picker_continuation(
    state: &mut AppState,
    continuation: PickerContinuation,
    advance_onboarding: bool,
    status_message: Option<String>,
) -> Vec<Effect> {
    match continuation {
        PickerContinuation::Close => Vec::new(),
        PickerContinuation::ReturnToConfig {
            route,
            scope,
            onboarding_entry_page,
        } => vec![Effect::LoadConfig(Some(ConfigOpenTarget {
            route,
            scope,
            onboarding_entry_page,
            status_message,
        }))],
        PickerContinuation::ReturnToOnboarding => {
            if let Some(onboarding) = state.find_onboarding_mut() {
                if advance_onboarding {
                    let index = onboarding.current.index();
                    if let Some(status) = onboarding.statuses.get_mut(index) {
                        *status = crate::onboarding::StepStatus::Done;
                    }
                    onboarding.return_to_hub(index, status_message);
                } else {
                    onboarding.return_to_hub(onboarding.current.index(), status_message);
                }
            }
            Vec::new()
        }
        PickerContinuation::EnterAutoMode => vec![write_mode(state, ApprovalMode::Auto)],
    }
}
