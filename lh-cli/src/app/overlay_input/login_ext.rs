use super::handle_inline_editor_key;
use crate::{
    app::{
        effect::Effect,
        state::{AppState, ConfigOpenTarget, Overlay},
    },
    extension_setup::{ExtensionSetupContinuation, ExtensionSetupFlow, ExtensionSetupOutcome},
    keymap::Action,
    login::{CustomProviderForm, LoginContinuation, LoginFlow, LoginOutcome, LoginStage},
    terminal::Key,
    ui::FormOutcome,
};

pub(super) fn handle_login(
    state: &mut AppState,
    mut flow: LoginFlow,
    key: Key,
    action: Option<Action>,
) -> Vec<Effect> {
    if matches!(key, Key::Esc) {
        if matches!(flow.cancel(), LoginOutcome::Close) {
            return cancel_login_continuation(flow.continuation);
        }
        state.push_overlay(Overlay::Login(flow));
        return Vec::new();
    }
    if let LoginStage::CustomProvider(form) = &mut flow.stage {
        match form.dialog.handle_key(key) {
            FormOutcome::Submitted(values) => {
                let spec = CustomProviderForm::spec_from_values(&values);
                state.push_overlay(Overlay::Login(flow));
                return vec![Effect::CreateCustomProvider(spec)];
            }
            FormOutcome::Cancelled => {
                if matches!(flow.cancel(), LoginOutcome::Close) {
                    return cancel_login_continuation(flow.continuation);
                }
                state.push_overlay(Overlay::Login(flow));
                return Vec::new();
            }
            FormOutcome::Consumed | FormOutcome::Ignored => {
                state.push_overlay(Overlay::Login(flow));
                return Vec::new();
            }
        }
    }
    if let Some(editor) = flow.active_editor_mut()
        && handle_inline_editor_key(editor, key, action)
    {
        flow.sync_filter();
        state.push_overlay(Overlay::Login(flow));
        return Vec::new();
    }
    match key {
        Key::Up => flow.move_up(),
        Key::Down => flow.move_down(),
        Key::Backspace => flow.backspace(),
        Key::Char(character) => flow.input(&character.to_string()),
        Key::Enter => {
            let outcome = flow.confirm();
            return match outcome {
                LoginOutcome::StoreKey { provider_id, key } => {
                    state.push_overlay(Overlay::Login(flow));
                    vec![Effect::StoreApiKey {
                        provider: provider_id,
                        key,
                    }]
                }
                LoginOutcome::Remove {
                    provider_id,
                    method,
                } => {
                    state.push_overlay(Overlay::Login(flow));
                    vec![Effect::RemoveCredential {
                        provider: provider_id,
                        method,
                    }]
                }
                LoginOutcome::BeginSubscription {
                    provider_id,
                    method,
                } => {
                    state.push_overlay(Overlay::Login(flow));
                    vec![Effect::BeginSubscription {
                        provider: provider_id,
                        method,
                    }]
                }
                LoginOutcome::CreateCustomProvider(spec) => {
                    state.push_overlay(Overlay::Login(flow));
                    vec![Effect::CreateCustomProvider(spec)]
                }
                LoginOutcome::Close => cancel_login_continuation(flow.continuation),
                LoginOutcome::None => {
                    state.push_overlay(Overlay::Login(flow));
                    Vec::new()
                }
            };
        }
        _ => {}
    }
    state.push_overlay(Overlay::Login(flow));
    Vec::new()
}

pub(super) fn cancel_login_continuation(continuation: LoginContinuation) -> Vec<Effect> {
    match continuation {
        LoginContinuation::Close | LoginContinuation::ReturnToOnboarding => Vec::new(),
        LoginContinuation::ReturnToConfig {
            route,
            scope,
            onboarding_entry_page,
        } => vec![Effect::LoadConfig(Some(ConfigOpenTarget {
            route,
            scope,
            onboarding_entry_page,
            status_message: None,
        }))],
    }
}

fn close_extension_setup(continuation: ExtensionSetupContinuation) -> Vec<Effect> {
    match continuation {
        ExtensionSetupContinuation::Close | ExtensionSetupContinuation::ReturnToOnboarding => {
            Vec::new()
        }
        ExtensionSetupContinuation::ReturnToConfig {
            route,
            scope,
            onboarding_entry_page,
        } => vec![Effect::LoadConfig(Some(ConfigOpenTarget {
            route,
            scope,
            onboarding_entry_page,
            status_message: None,
        }))],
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
