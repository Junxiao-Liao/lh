use crate::{
    app::{
        effect::Effect,
        state::{AppState, ConfigOpenTarget, Overlay},
    },
    extension_setup::{ExtensionSetupContinuation, ExtensionSetupFlow, ExtensionSetupOutcome},
    keymap::Action,
    login::{LoginFlow, LoginOutcome},
    terminal::Key,
};

pub(super) fn handle_login(
    state: &mut AppState,
    mut flow: LoginFlow,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    let was_signing_in = flow.is_signing_in();
    match flow.handle_key(key, action) {
        LoginOutcome::Close => vec![Effect::EndSubscription],
        LoginOutcome::Stay if was_signing_in && !flow.is_signing_in() => {
            state.push_overlay(Overlay::Login(flow));
            vec![Effect::EndSubscription]
        }
        outcome => {
            state.push_overlay(Overlay::Login(flow));
            login_effects(outcome)
        }
    }
}

pub(super) fn login_effects(outcome: LoginOutcome) -> Vec<Effect> {
    let effect = match outcome {
        LoginOutcome::Stay | LoginOutcome::Close => None,
        LoginOutcome::StoreKey { provider_id, key } => Some(Effect::StoreApiKey {
            provider: provider_id,
            key,
        }),
        LoginOutcome::Remove {
            provider_id,
            method,
        } => Some(Effect::RemoveCredential {
            provider: provider_id,
            method,
        }),
        LoginOutcome::BeginSubscription {
            provider_id,
            method,
        } => Some(Effect::BeginSubscription {
            provider: provider_id,
            method,
        }),
        LoginOutcome::CreateCustomProvider(spec) => Some(Effect::CreateCustomProvider(spec)),
    };
    effect.into_iter().collect()
}

fn close_extension_setup(continuation: ExtensionSetupContinuation) -> Vec<Effect> {
    match continuation {
        ExtensionSetupContinuation::ReturnToOnboarding => Vec::new(),
        ExtensionSetupContinuation::ReturnToConfig { route, scope } => {
            vec![Effect::LoadConfig(Some(ConfigOpenTarget {
                route,
                scope,
                status_message: None,
            }))]
        }
    }
}

pub(super) fn handle_extension_setup(
    state: &mut AppState,
    mut flow: ExtensionSetupFlow,
    key: Key,
) -> Vec<Effect> {
    match flow.handle_key(key) {
        ExtensionSetupOutcome::None => {
            state.push_overlay(Overlay::ExtensionSetup(Box::new(flow)));
            Vec::new()
        }
        ExtensionSetupOutcome::Close => close_extension_setup(flow.continuation),
        ExtensionSetupOutcome::OpenAiAuthoring => {
            state.drop_suspended_onboarding();
            if let Some(session) = state.active_session_mut() {
                session.composer.set_text("/extension-authoring ");
            }
            Vec::new()
        }
        ExtensionSetupOutcome::CreateCustomProvider(spec) => {
            state.push_overlay(Overlay::ExtensionSetup(Box::new(flow)));
            vec![Effect::CreateCustomProvider(spec)]
        }
        ExtensionSetupOutcome::CreateStarter { spec, scope } => {
            state.push_overlay(Overlay::ExtensionSetup(Box::new(flow)));
            vec![Effect::CreateStarterExtension { spec, scope }]
        }
        ExtensionSetupOutcome::Install { source, scope } => {
            state.push_overlay(Overlay::ExtensionSetup(Box::new(flow)));
            vec![Effect::InstallExtension { source, scope }]
        }
    }
}
