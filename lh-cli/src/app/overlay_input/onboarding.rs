use lh_core::api::config::WriteScope;

use crate::{
    app::{
        effect::Effect,
        state::{AppState, Overlay},
    },
    keymap::Action,
    login::{LoginContinuation, LoginFlow, LoginOutcome},
    models::{
        ModelEffortCommit, ModelEffortKeyOutcome, ModelEffortPicker, ModelEffortStage, ModelSlot,
        PickerContinuation, format_effort, handle_model_effort_key,
    },
    onboarding::{OnboardingFlow, OnboardingStep, SetupFocus, edit_modes, permission_modes},
    terminal::Key,
};

fn ensure_onboarding_selection_visible(state: &AppState, flow: &mut OnboardingFlow) {
    if flow.current == OnboardingStep::Model || !matches!(flow.focus, SetupFocus::Content) {
        return;
    }
    let rows = crate::onboarding::row_lines_for_step(
        flow.current,
        state.providers.len(),
        &state.extensions,
    );
    let Some((line_index, _)) = rows
        .iter()
        .find(|(_, row_index)| *row_index == flow.content_index)
        .copied()
    else {
        return;
    };
    let description_lines =
        crate::onboarding::onboarding_description_lines(flow.current, state.width as usize);
    let viewport = (state.height as usize)
        .saturating_sub(9 + description_lines.len() + usize::from(flow.status_message.is_some()))
        .max(1);
    if line_index < flow.scroll {
        flow.scroll = line_index;
    } else if line_index >= flow.scroll + viewport {
        flow.scroll = line_index + 1 - viewport;
    }
}

fn cycle_onboarding_step(
    state: &mut AppState,
    mut flow: OnboardingFlow,
    forward: bool,
) -> Vec<Effect> {
    let count = OnboardingStep::ALL.len();
    let current = if flow.in_hub {
        flow.content_index.min(count)
    } else {
        flow.current.index()
    };
    let next = if forward {
        (current + 1) % count
    } else {
        current.checked_sub(1).unwrap_or(count - 1)
    };
    let Some(step) = OnboardingStep::ALL.get(next).copied() else {
        state.push_overlay(Overlay::Onboarding(Box::new(flow)));
        return Vec::new();
    };
    if flow.in_hub {
        flow.open_step(step);
    } else {
        flow.jump_to(step);
    }
    flow.sync_content_index_for_step(&state.mode, &state.edit_mode);
    let effects = maybe_load_onboarding_step_models(state, &mut flow);
    state.push_overlay(Overlay::Onboarding(Box::new(flow)));
    effects
}

pub(super) fn handle_onboarding(
    state: &mut AppState,
    mut flow: OnboardingFlow,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    let has_provider = state.providers.iter().any(|p| p.configured);
    let has_model = state
        .active_session()
        .is_some_and(|s| !s.model.is_empty() && s.model != rust_i18n::t!("app.no_model").as_ref());

    if flow.confirm_quit {
        if matches!(key, Key::Enter) {
            state.drop_suspended_onboarding();
            return Vec::new();
        }
        if matches!(key, Key::Esc) {
            flow.confirm_quit = false;
        }
        state.push_overlay(Overlay::Onboarding(Box::new(flow)));
        return Vec::new();
    }

    if matches!(key, Key::Ctrl('s')) {
        flow.scope = match flow.scope {
            WriteScope::Project => WriteScope::Global,
            WriteScope::Global => WriteScope::Project,
        };
        if let Some(picker) = &mut flow.model_picker {
            picker.scope = flow.scope;
        }
        state.push_overlay(Overlay::Onboarding(Box::new(flow)));
        return Vec::new();
    }

    if flow.in_hub {
        return handle_hub(state, flow, key, has_provider, has_model);
    }

    let numeric_effort_active = flow.current == OnboardingStep::Model
        && flow
            .model_picker
            .as_ref()
            .is_some_and(|picker| picker.numeric_mode);
    let effort_stage_active = flow.current == OnboardingStep::Model
        && flow
            .model_picker
            .as_ref()
            .is_some_and(|picker| picker.in_effort_stage());
    if matches!(key, Key::Esc) && !numeric_effort_active && !effort_stage_active {
        flow.return_to_hub(flow.current.index(), None);
        state.push_overlay(Overlay::Onboarding(Box::new(flow)));
        return Vec::new();
    }

    if matches!(key, Key::Tab | Key::BackTab) {
        return cycle_onboarding_step(state, flow, matches!(key, Key::Tab));
    }

    match handle_step(state, flow, key, action) {
        StepOutcome::Done(effects) => effects,
        StepOutcome::Continue(mut flow) => {
            if matches!(key, Key::Up | Key::Down) {
                ensure_onboarding_selection_visible(state, &mut flow);
            }
            state.push_overlay(Overlay::Onboarding(Box::new(flow)));
            Vec::new()
        }
    }
}

enum StepOutcome {
    Done(Vec<Effect>),
    Continue(OnboardingFlow),
}

fn handle_hub(
    state: &mut AppState,
    mut flow: OnboardingFlow,
    key: Key,
    has_provider: bool,
    has_model: bool,
) -> Vec<Effect> {
    match key {
        Key::Up => flow.move_content_up(7),
        Key::Down => flow.move_content_down(7),
        Key::Tab => return cycle_onboarding_step(state, flow, true),
        Key::BackTab => return cycle_onboarding_step(state, flow, false),
        Key::Enter => {
            let selected = flow.content_index.min(6);
            if selected == 6 {
                if has_provider && has_model {
                    state.drop_suspended_onboarding();
                    return Vec::new();
                }
                let missing = if has_provider { 1 } else { 0 };
                flow.content_index = missing;
                flow.status_message = Some((
                    rust_i18n::t!("onboarding.hub_start_locked").to_string(),
                    true,
                ));
            } else if let Some(step) = OnboardingStep::ALL.get(selected).copied() {
                if step == OnboardingStep::Extensions {
                    state.push_overlay(Overlay::Onboarding(Box::new(flow)));
                    state.push_overlay(Overlay::ExtensionSetup(Box::new(
                        crate::extension_setup::ExtensionSetupFlow::new(
                            crate::extension_setup::ExtensionSetupContinuation::ReturnToOnboarding,
                        ),
                    )));
                    return Vec::new();
                }
                flow.open_step(step);
                flow.sync_content_index_for_step(&state.mode, &state.edit_mode);
                let effects = maybe_load_onboarding_step_models(state, &mut flow);
                state.push_overlay(Overlay::Onboarding(Box::new(flow)));
                return effects;
            }
        }
        Key::Esc => {
            if has_provider && has_model {
                state.drop_suspended_onboarding();
                return Vec::new();
            }
            flow.confirm_quit = true;
        }
        _ => {}
    }
    state.push_overlay(Overlay::Onboarding(Box::new(flow)));
    Vec::new()
}

fn handle_step(
    state: &mut AppState,
    mut flow: OnboardingFlow,
    key: Key,
    action: Option<Action>,
) -> StepOutcome {
    match flow.current {
        OnboardingStep::Provider => {
            let count = state.providers.len() + 1;
            match key {
                Key::Up => flow.move_content_up(count),
                Key::Down => flow.move_content_down(count),
                Key::Enter => {
                    let selected_idx = flow.content_index;
                    state.push_overlay(Overlay::Onboarding(Box::new(flow)));
                    let mut login = LoginFlow::with_continuation(
                        state.providers.clone(),
                        false,
                        LoginContinuation::ReturnToOnboarding,
                    );
                    login.direct_from_onboarding = true;
                    for _ in 0..selected_idx.min(state.providers.len()) {
                        login.move_down();
                    }
                    let outcome = login.confirm();
                    state.push_overlay(Overlay::Login(login));
                    if let LoginOutcome::BeginSubscription {
                        provider_id,
                        method,
                    } = outcome
                    {
                        return StepOutcome::Done(vec![Effect::BeginSubscription {
                            provider: provider_id,
                            method,
                        }]);
                    }
                    return StepOutcome::Done(Vec::new());
                }
                _ => {}
            }
        }
        OnboardingStep::Model => {
            if flow.model_picker.is_none() {
                let effects = maybe_load_onboarding_step_models(state, &mut flow);
                state.push_overlay(Overlay::Onboarding(Box::new(flow)));
                return StepOutcome::Done(effects);
            }
            if let Some(picker) = &mut flow.model_picker
                && let ModelEffortKeyOutcome::Commit(ModelEffortCommit::Set {
                    slot,
                    model,
                    effort,
                    ..
                }) = handle_model_effort_key(picker, key, action)
            {
                let scope = picker.scope;
                let session = state.active_id.clone();
                flow.return_to_hub(
                    6,
                    Some(rust_i18n::t!("onboarding.hub_saved_model").to_string()),
                );
                state.push_overlay(Overlay::Onboarding(Box::new(flow)));
                return StepOutcome::Done(vec![
                    Effect::SetModel {
                        session,
                        reference: model,
                        scope,
                    },
                    Effect::WriteSetting {
                        key: slot.effort_key().to_owned(),
                        value: format_effort(effort),
                        scope,
                    },
                ]);
            }
        }
        OnboardingStep::Permissions => {
            let modes = permission_modes();
            match key {
                Key::Up => flow.move_content_up(modes.len()),
                Key::Down => flow.move_content_down(modes.len()),
                Key::Enter => {
                    if let Some((mode_id, _, _)) = modes.get(flow.content_index) {
                        flow.return_to_hub(
                            2,
                            Some(rust_i18n::t!("onboarding.hub_saved_permissions").to_string()),
                        );
                        let scope = flow.scope;
                        state.push_overlay(Overlay::Onboarding(Box::new(flow)));
                        return StepOutcome::Done(vec![Effect::WriteSetting {
                            key: "approval.mode".to_owned(),
                            value: (*mode_id).to_owned(),
                            scope,
                        }]);
                    }
                }
                _ => {}
            }
        }
        OnboardingStep::Editing => {
            let modes = edit_modes();
            match key {
                Key::Up => flow.move_content_up(modes.len()),
                Key::Down => flow.move_content_down(modes.len()),
                Key::Enter => {
                    if let Some((mode_id, _, _)) = modes.get(flow.content_index) {
                        flow.return_to_hub(
                            3,
                            Some(rust_i18n::t!("onboarding.hub_saved_editing").to_string()),
                        );
                        let scope = flow.scope;
                        state.push_overlay(Overlay::Onboarding(Box::new(flow)));
                        return StepOutcome::Done(vec![Effect::WriteSetting {
                            key: "edit.mode".to_owned(),
                            value: (*mode_id).to_owned(),
                            scope,
                        }]);
                    }
                }
                _ => {}
            }
        }
        OnboardingStep::Subagents => match key {
            Key::Up => flow.move_content_up(1),
            Key::Down => flow.move_content_down(1),
            _ => {}
        },
        OnboardingStep::Extensions => {
            let total = state.extensions.len().max(1);
            match key {
                Key::Up => flow.move_content_up(total),
                Key::Down => flow.move_content_down(total),
                _ => {}
            }
        }
    }
    StepOutcome::Continue(flow)
}

pub(crate) fn maybe_load_onboarding_step_models(
    state: &AppState,
    flow: &mut OnboardingFlow,
) -> Vec<Effect> {
    flow.sync_content_index_for_step(&state.mode, &state.edit_mode);
    if flow.current != OnboardingStep::Model || flow.model_picker.is_some() {
        return Vec::new();
    }
    let active_model = state
        .active_session()
        .map(|s| s.model.clone())
        .filter(|m| !m.is_empty() && m != rust_i18n::t!("app.no_model").as_ref());
    let provider_names: Vec<String> = state.providers.iter().map(|p| p.id.clone()).collect();
    flow.set_model_picker(ModelEffortPicker::loading(crate::models::ModelPickerInit {
        slot: ModelSlot::Primary,
        active_model,
        inherited_summary: None,
        initial_effort: state.thinking,
        providers: provider_names,
        scope: flow.scope,
        stage: ModelEffortStage::ChooseModel,
        continuation: PickerContinuation::ReturnToOnboarding,
    }));
    vec![Effect::LoadOnboardingModels { scope: flow.scope }]
}
