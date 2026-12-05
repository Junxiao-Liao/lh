use lh_core::WriteScope;

use super::{
    effect::Effect,
    state::{AppState, Overlay},
};
use crate::{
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
        &state.acp_agents,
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

pub(super) fn handle_onboarding(
    state: &mut AppState,
    mut flow: OnboardingFlow,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    let has_provider = state.providers.iter().any(|p| p.configured);
    let has_model = state
        .active_session()
        .is_some_and(|s| !s.model.is_empty() && s.model != "no model");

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
        match key {
            Key::Up => flow.move_content_up(7),
            Key::Down | Key::Tab => flow.move_content_down(7),
            Key::BackTab => flow.move_content_up(7),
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
        return Vec::new();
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

    match flow.current {
        OnboardingStep::Provider => {
            let count = state.providers.len() + 1;
            match key {
                Key::Up => flow.move_content_up(count),
                Key::Down | Key::Tab => flow.move_content_down(count),
                Key::BackTab => flow.move_content_up(count),
                Key::Enter => {
                    let selected_idx = flow.content_index;
                    state.push_overlay(Overlay::Onboarding(Box::new(flow)));
                    let mut login = LoginFlow::with_continuation(
                        state.providers.clone(),
                        false,
                        LoginContinuation::ReturnToOnboarding,
                    );
                    login.direct_from_onboarding = true;
                    let moves = selected_idx.min(state.providers.len());
                    for _ in 0..moves {
                        login.move_down();
                    }
                    let outcome = login.confirm();
                    state.push_overlay(Overlay::Login(login));
                    if let LoginOutcome::BeginSubscription {
                        provider_id,
                        method,
                    } = outcome
                    {
                        return vec![Effect::BeginSubscription {
                            provider: provider_id,
                            method,
                        }];
                    }
                    return Vec::new();
                }
                _ => {}
            }
        }
        OnboardingStep::Model => {
            if flow.model_picker.is_none() {
                let effects = maybe_load_onboarding_step_models(state, &mut flow);
                state.push_overlay(Overlay::Onboarding(Box::new(flow)));
                return effects;
            }
            if let Some(picker) = &mut flow.model_picker {
                match handle_model_effort_key(picker, key, action) {
                    ModelEffortKeyOutcome::Commit(commit) => {
                        if let ModelEffortCommit::Set {
                            slot,
                            model,
                            effort,
                            ..
                        } = commit
                        {
                            let scope = picker.scope;
                            let session = state.tabs.active_id().unwrap_or("").to_owned();
                            flow.return_to_hub(
                                6,
                                Some(rust_i18n::t!("onboarding.hub_saved_model").to_string()),
                            );
                            state.push_overlay(Overlay::Onboarding(Box::new(flow)));
                            return vec![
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
                            ];
                        }
                    }
                    ModelEffortKeyOutcome::Close
                    | ModelEffortKeyOutcome::SkipAutoMode
                    | ModelEffortKeyOutcome::Consumed => {}
                }
            }
        }
        OnboardingStep::Permissions => {
            let modes = permission_modes();
            match key {
                Key::Up => flow.move_content_up(modes.len()),
                Key::Down | Key::Tab => flow.move_content_down(modes.len()),
                Key::BackTab => flow.move_content_up(modes.len()),
                Key::Enter => {
                    if let Some((mode_id, _, _)) = modes.get(flow.content_index) {
                        flow.return_to_hub(
                            2,
                            Some(rust_i18n::t!("onboarding.hub_saved_permissions").to_string()),
                        );
                        let scope = flow.scope;
                        state.push_overlay(Overlay::Onboarding(Box::new(flow)));
                        return vec![Effect::WriteSetting {
                            key: "approval.mode".to_owned(),
                            value: (*mode_id).to_owned(),
                            scope,
                        }];
                    }
                }
                _ => {}
            }
        }
        OnboardingStep::Editing => {
            let modes = edit_modes();
            match key {
                Key::Up => flow.move_content_up(modes.len()),
                Key::Down | Key::Tab => flow.move_content_down(modes.len()),
                Key::BackTab => flow.move_content_up(modes.len()),
                Key::Enter => {
                    if let Some((mode_id, _, _)) = modes.get(flow.content_index) {
                        flow.return_to_hub(
                            3,
                            Some(rust_i18n::t!("onboarding.hub_saved_editing").to_string()),
                        );
                        let scope = flow.scope;
                        state.push_overlay(Overlay::Onboarding(Box::new(flow)));
                        return vec![Effect::WriteSetting {
                            key: "edit.mode".to_owned(),
                            value: (*mode_id).to_owned(),
                            scope,
                        }];
                    }
                }
                _ => {}
            }
        }
        OnboardingStep::Subagents => {
            let has_backend = state.acp_agents.iter().any(|agent| agent.enabled);
            let total_rows = 2 + usize::from(has_backend) + state.acp_agents.len();
            match key {
                Key::Up => flow.move_content_up(total_rows),
                Key::Down | Key::Tab => flow.move_content_down(total_rows),
                Key::BackTab => flow.move_content_up(total_rows),
                Key::Left | Key::Right if has_backend && flow.content_index == 1 => {
                    let mut runners = vec!["lh".to_owned()];
                    for agent in &state.acp_agents {
                        if agent.enabled {
                            runners.push(agent.name.clone());
                        }
                    }
                    if runners.len() > 1 {
                        let current_pos = runners
                            .iter()
                            .position(|r| r == &state.subagent_runner)
                            .unwrap_or(0);
                        let next_pos = if matches!(key, Key::Right) {
                            (current_pos + 1) % runners.len()
                        } else {
                            (current_pos + runners.len() - 1) % runners.len()
                        };
                        let scope = flow.scope;
                        state.push_overlay(Overlay::Onboarding(Box::new(flow)));
                        return vec![Effect::WriteSetting {
                            key: "subagents.backend".to_owned(),
                            value: runners[next_pos].clone(),
                            scope,
                        }];
                    }
                }
                Key::Char(' ') | Key::Enter => {
                    let idx = flow.content_index;
                    let scope = flow.scope;
                    let add_row = if has_backend {
                        2 + state.acp_agents.len()
                    } else {
                        1 + state.acp_agents.len()
                    };
                    if idx == add_row {
                        state.push_overlay(Overlay::Onboarding(Box::new(flow)));
                        let mut setup = crate::extension_setup::ExtensionSetupFlow::new(
                            crate::extension_setup::ExtensionSetupContinuation::ReturnToOnboarding,
                        );
                        setup.open_external_agent();
                        state.push_overlay(Overlay::ExtensionSetup(Box::new(setup)));
                        return Vec::new();
                    }
                    state.push_overlay(Overlay::Onboarding(Box::new(flow)));
                    if idx == 0 {
                        let next_val = if state.subagent_general_enabled {
                            "false"
                        } else {
                            "true"
                        };
                        return vec![Effect::WriteSetting {
                            key: "subagents.general.enabled".to_owned(),
                            value: next_val.to_owned(),
                            scope,
                        }];
                    }
                    if has_backend && idx == 1 {
                        let mut runners = vec!["lh".to_owned()];
                        for agent in &state.acp_agents {
                            if agent.enabled {
                                runners.push(agent.name.clone());
                            }
                        }
                        let current_pos = runners
                            .iter()
                            .position(|r| r == &state.subagent_runner)
                            .unwrap_or(0);
                        let next_runner = runners[(current_pos + 1) % runners.len()].clone();
                        return vec![Effect::WriteSetting {
                            key: "subagents.backend".to_owned(),
                            value: next_runner,
                            scope,
                        }];
                    }
                    let agent_idx = idx.saturating_sub(if has_backend { 2 } else { 1 });
                    if let Some(agent) = state.acp_agents.get(agent_idx) {
                        let next_val = if agent.enabled { "false" } else { "true" };
                        return vec![Effect::WriteSetting {
                            key: format!("subagents.external.{}.enabled", agent.name),
                            value: next_val.to_owned(),
                            scope,
                        }];
                    }
                    return Vec::new();
                }
                _ => {}
            }
        }
        OnboardingStep::Extensions => {
            let total = state.extensions.len().max(1);
            match key {
                Key::Up => flow.move_content_up(total),
                Key::Down | Key::Tab => flow.move_content_down(total),
                Key::BackTab => flow.move_content_up(total),
                Key::Char(' ') | Key::Enter => {
                    if let Some(ext) =
                        crate::onboarding::flat_ordered_extensions(&state.extensions)
                            .get(flow.content_index)
                        && let Some(agent) = &ext.acp_agent
                    {
                        let next_val = if agent.enabled { "false" } else { "true" };
                        let key_name = format!("subagents.external.{}.enabled", agent.name);
                        let scope = flow.scope;
                        state.push_overlay(Overlay::Onboarding(Box::new(flow)));
                        return vec![Effect::WriteSetting {
                            key: key_name,
                            value: next_val.to_owned(),
                            scope,
                        }];
                    }
                }
                _ => {}
            }
        }
    }

    if matches!(key, Key::Up | Key::Down) {
        ensure_onboarding_selection_visible(state, &mut flow);
    }
    state.push_overlay(Overlay::Onboarding(Box::new(flow)));
    Vec::new()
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
        .filter(|m| !m.is_empty() && m != "no model");
    let provider_names: Vec<String> = state.providers.iter().map(|p| p.id.clone()).collect();
    flow.set_model_picker(ModelEffortPicker::loading(
        ModelSlot::Primary,
        active_model,
        None,
        state.thinking,
        provider_names,
        flow.scope,
        ModelEffortStage::ChooseModel,
        PickerContinuation::ReturnToOnboarding,
    ));
    vec![Effect::LoadOnboardingModels { scope: flow.scope }]
}
