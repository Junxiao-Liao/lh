use rust_i18n::t;

use super::set_onboarding_status_message;
use crate::{
    app::{
        effect::Effect,
        state::{AppState, EngineMessage, Overlay, ToastKind},
    },
    models::{
        ModelEffortPicker, ModelEffortStage, ModelPickerTarget, ModelSlot, PickerContinuation,
    },
};

pub(super) fn handle(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    match message {
        EngineMessage::ModelsLoaded {
            target,
            scope,
            focus_effort,
            catalog,
        } => {
            let slot = target.slot();
            let active_model = match state.active_overlay() {
                Some(Overlay::ModelEffort(existing)) => existing.active_model.clone(),
                _ => match slot {
                    ModelSlot::Primary => state
                        .active_session()
                        .map(|session| session.model.clone())
                        .filter(|model| model != t!("app.no_model").as_ref() && !model.is_empty()),
                    ModelSlot::Reviewer => state.reviewer_model.clone(),
                    _ => None,
                },
            };
            let inherited_summary = slot.parent().and_then(|_| {
                state
                    .active_session()
                    .map(|session| session.model.clone())
                    .filter(|model| model != t!("app.no_model").as_ref() && !model.is_empty())
                    .map(|m| {
                        format!(
                            "{} · {}",
                            crate::models::short_model_name(&m),
                            crate::models::effort_label(state.thinking)
                        )
                    })
            });
            let (existing_filter, existing_scope) = match state.active_overlay() {
                Some(Overlay::ModelEffort(existing)) => {
                    (existing.search_editor.text(), Some(existing.scope))
                }
                _ => (String::new(), None),
            };
            let auto_mode_skip = matches!(target, ModelPickerTarget::AutoModeReviewer);
            let focus = if focus_effort {
                ModelEffortStage::ChooseEffort
            } else {
                ModelEffortStage::ChooseModel
            };
            let mut picker = ModelEffortPicker::new(
                crate::models::ModelPickerInit {
                    slot,
                    active_model,
                    inherited_summary,
                    initial_effort: state.thinking,
                    providers: Vec::new(),
                    scope: existing_scope.unwrap_or(scope),
                    stage: focus,
                    continuation: target.continuation(),
                },
                crate::models::ModelCatalog {
                    providers: catalog.providers,
                    warnings: catalog.warnings,
                    entries: catalog.entries,
                },
            );
            if auto_mode_skip {
                picker.enable_auto_mode_skip();
            }
            if !existing_filter.is_empty() {
                picker.filter_input(&existing_filter);
            }
            if matches!(state.active_overlay(), Some(Overlay::ModelEffort(_))) {
                state.replace_overlay(Overlay::ModelEffort(Box::new(picker)));
            } else {
                state.push_overlay(Overlay::ModelEffort(Box::new(picker)));
            }
            Vec::new()
        }
        EngineMessage::ConfigModelSlotLoaded {
            slot,
            scope,
            catalog,
        } => {
            if let Some(Overlay::Config(surface)) = state.active_overlay_mut()
                && let Some(crate::config::ConfigEdit::ModelEffort(picker)) = &mut surface.edit
                && picker.slot == slot
            {
                picker.scope = scope;
                picker.set_catalog(catalog.providers, catalog.warnings, catalog.entries);
            }
            Vec::new()
        }
        EngineMessage::OnboardingModelsLoaded { scope: _, catalog } => {
            let active_model = state
                .active_session()
                .map(|s| s.model.clone())
                .filter(|m| !m.is_empty() && m != t!("app.no_model").as_ref());
            let thinking = state.thinking;
            if let Some(flow) = state.find_onboarding_mut() {
                if let Some(picker) = &mut flow.model_picker {
                    picker.scope = flow.scope;
                    picker.set_catalog(catalog.providers, catalog.warnings, catalog.entries);
                } else {
                    flow.set_model_picker(ModelEffortPicker::new(
                        crate::models::ModelPickerInit {
                            slot: ModelSlot::Primary,
                            active_model,
                            inherited_summary: None,
                            initial_effort: thinking,
                            providers: Vec::new(),
                            scope: flow.scope,
                            stage: ModelEffortStage::ChooseModel,
                            continuation: PickerContinuation::ReturnToOnboarding,
                        },
                        crate::models::ModelCatalog {
                            providers: catalog.providers,
                            warnings: catalog.warnings,
                            entries: catalog.entries,
                        },
                    ));
                }
            }
            Vec::new()
        }
        EngineMessage::ModelWindowLoaded { session, window } => {
            if let Some(session_state) = state.sessions.get_mut(&session) {
                session_state.ctx_window = window;
            }
            Vec::new()
        }
        EngineMessage::ModelSet {
            reference,
            scope,
            result,
        } => {
            match result {
                Ok(()) => {
                    let message = t!(
                        "app.model_set_saved",
                        reference = reference,
                        scope = scope.as_str()
                    )
                    .to_string();
                    state.set_toast(message.clone(), ToastKind::Success);
                    set_onboarding_status_message(state, message, false);
                }
                Err(error) => {
                    state.set_toast(error.clone(), ToastKind::Error);
                    set_onboarding_status_message(state, error, true);
                }
            }
            Vec::new()
        }
        _ => Vec::new(),
    }
}
