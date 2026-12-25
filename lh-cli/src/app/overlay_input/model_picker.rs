use lh_core::api::{config::WriteScope, tools::ApprovalMode};
use rust_i18n::t;

use crate::{
    app::{
        effect::Effect,
        state::{AppState, Overlay, ToastKind},
        update::write_mode,
    },
    keymap::Action,
    models::{
        ModelEffortCommit, ModelEffortKeyOutcome, ModelEffortPicker, ModelEffortStage,
        ModelPickerInit, ModelSlot, PickerContinuation, format_effort, handle_model_effort_key,
        model_with_effort, strings,
    },
    onboarding::SetupItem,
    terminal::Key,
};

pub(crate) fn open_session_model(
    state: &mut AppState,
    provider_or_search: &str,
    stage: ModelEffortStage,
) -> Vec<Effect> {
    let text = provider_or_search.trim();
    let is_provider = |id: &String| id.eq_ignore_ascii_case(text);
    let provider = state.provider_ids().into_iter().find(is_provider);
    let init = session_model(state, WriteScope::Project, stage, PickerContinuation::Close);
    let mut picker = ModelEffortPicker::loading(init);
    if provider.is_none() {
        picker.search_editor.set_text(text);
    }
    show(state, picker, provider)
}

pub(crate) fn open_setup_model(state: &mut AppState, scope: WriteScope) -> Vec<Effect> {
    let init = session_model(
        state,
        scope,
        ModelEffortStage::ChooseModel,
        PickerContinuation::ReturnToOnboarding,
    );
    show(state, ModelEffortPicker::loading(init), None)
}

pub(crate) fn open_reviewer_model(state: &mut AppState) -> Vec<Effect> {
    let init = ModelPickerInit {
        slot: ModelSlot::Reviewer,
        active_model: state.reviewer_model.clone(),
        inherited_summary: state
            .active_model()
            .map(|model| model_with_effort(&model, state.thinking)),
        initial_effort: state.thinking,
        providers: state.provider_ids(),
        scope: WriteScope::Project,
        stage: ModelEffortStage::ChooseModel,
        continuation: PickerContinuation::EnterAutoMode,
    };
    show(state, ModelEffortPicker::loading(init), None)
}

fn session_model(
    state: &AppState,
    scope: WriteScope,
    stage: ModelEffortStage,
    continuation: PickerContinuation,
) -> ModelPickerInit {
    ModelPickerInit {
        slot: ModelSlot::Primary,
        active_model: state.active_model(),
        inherited_summary: None,
        initial_effort: state.thinking,
        providers: state.provider_ids(),
        scope,
        stage,
        continuation,
    }
}

fn show(
    state: &mut AppState,
    picker: ModelEffortPicker,
    provider_filter: Option<String>,
) -> Vec<Effect> {
    state.push_overlay(Overlay::ModelEffort(Box::new(picker)));
    vec![Effect::LoadModels { provider_filter }]
}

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
    mut picker: Box<ModelEffortPicker>,
    key: Key,
    action: Option<Action>,
    is_interrupt: bool,
) -> Vec<Effect> {
    if is_interrupt {
        return Vec::new();
    }
    match handle_model_effort_key(&mut picker, key, action) {
        ModelEffortKeyOutcome::Close => Vec::new(),
        ModelEffortKeyOutcome::SkipAutoMode => {
            let next_after_auto = crate::modes::next(ApprovalMode::Auto, is_bundled_variant());
            vec![write_mode(state, next_after_auto)]
        }
        ModelEffortKeyOutcome::Commit(commit) => {
            let mut effects = save_choice(state, commit, picker.scope);
            match picker.continuation {
                PickerContinuation::Close => {}
                PickerContinuation::ReturnToOnboarding => {
                    if let Some(flow) = state.find_onboarding_mut() {
                        flow.selected = SetupItem::Start;
                    }
                }
                PickerContinuation::EnterAutoMode => {
                    effects.push(write_mode(state, ApprovalMode::Auto));
                }
            }
            effects
        }
        ModelEffortKeyOutcome::Consumed => {
            state.push_overlay(Overlay::ModelEffort(picker));
            Vec::new()
        }
    }
}

fn save_choice(state: &mut AppState, commit: ModelEffortCommit, scope: WriteScope) -> Vec<Effect> {
    match commit {
        ModelEffortCommit::Inherit { slot } => {
            state.set_toast(
                t!(strings::INHERIT_RESTORED, slot = slot.label()),
                ToastKind::Success,
            );
            vec![Effect::ResetConfig {
                keys: vec![slot.model_key().to_owned(), slot.effort_key().to_owned()],
                scope,
            }]
        }
        ModelEffortCommit::Set {
            slot,
            model,
            effort,
            effort_label,
        } => {
            state.set_toast(
                t!(
                    strings::SLOT_SET,
                    slot = slot.label(),
                    model = model,
                    effort = effort_label,
                    scope = scope.as_str()
                ),
                ToastKind::Success,
            );
            save_model(state, slot, model, format_effort(effort), scope)
        }
    }
}

fn save_model(
    state: &mut AppState,
    slot: ModelSlot,
    model: String,
    effort: String,
    scope: WriteScope,
) -> Vec<Effect> {
    if slot == ModelSlot::Primary {
        return vec![
            Effect::SetModel {
                session: state.active_id.clone(),
                reference: model,
                scope,
            },
            Effect::WriteConfig {
                entries: vec![(slot.effort_key().to_owned(), effort)],
                scope,
            },
        ];
    }
    if slot == ModelSlot::Reviewer {
        state.reviewer_model_configured = true;
    }
    vec![Effect::WriteConfig {
        entries: vec![
            (slot.model_key().to_owned(), model),
            (slot.effort_key().to_owned(), effort),
        ],
        scope,
    }]
}
