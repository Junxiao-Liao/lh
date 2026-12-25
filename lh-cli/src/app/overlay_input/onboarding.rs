use super::model_picker::open_setup_model;
use crate::{
    app::{
        effect::Effect,
        state::{AppState, Overlay},
    },
    extension_setup::{ExtensionSetupContinuation, ExtensionSetupFlow},
    login::{LoginContinuation, LoginFlow},
    onboarding::{OnboardingFlow, OnboardingOutcome},
    terminal::Key,
};

pub(crate) fn open_setup_if_needed(state: &mut AppState) {
    if let Some(missing) = state.setup_values().first_missing() {
        let flow = OnboardingFlow::starting_at(missing);
        state.push_overlay(Overlay::Onboarding(Box::new(flow)));
    }
}

pub(super) fn handle_onboarding(
    state: &mut AppState,
    mut flow: Box<OnboardingFlow>,
    key: Key,
) -> Vec<Effect> {
    let outcome = flow.handle_key(key, &state.setup_values());
    let scope = flow.scope;
    if matches!(outcome, OnboardingOutcome::Leave) {
        return Vec::new();
    }
    state.push_overlay(Overlay::Onboarding(flow));
    match outcome {
        OnboardingOutcome::Stay | OnboardingOutcome::Leave => Vec::new(),
        OnboardingOutcome::ChooseProvider => {
            let login = LoginFlow::log_in(
                state.providers.clone(),
                LoginContinuation::ReturnToOnboarding,
            );
            state.push_overlay(Overlay::Login(login));
            Vec::new()
        }
        OnboardingOutcome::ChooseModel => open_setup_model(state, scope),
        OnboardingOutcome::AddExtension => {
            let setup = ExtensionSetupFlow::new(ExtensionSetupContinuation::ReturnToOnboarding);
            state.push_overlay(Overlay::ExtensionSetup(Box::new(setup)));
            Vec::new()
        }
        OnboardingOutcome::Save { key, value, scope } => vec![Effect::WriteConfig {
            entries: vec![(key.to_owned(), value)],
            scope,
        }],
    }
}
