use rust_i18n::t;

use crate::{
    app::{
        effect::Effect,
        overlay_input,
        state::{AppState, ConfigOpenTarget, EngineMessage, Overlay, ToastKind},
    },
    login::{LoginContinuation, ProviderChoice},
};

pub(super) fn handle(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    match message {
        EngineMessage::CustomProviderCreated {
            provider,
            saved_path,
            result,
        } => custom_provider_created(state, provider, saved_path, result),
        EngineMessage::StarterExtensionCreated { name, result }
        | EngineMessage::ExtensionInstalled { name, result } => {
            extension_ready(state, name, result)
        }
        EngineMessage::SubscriptionUrl { provider, url } => {
            match url {
                Ok(url) => {
                    if let Some(Overlay::Login(flow)) = state.active_overlay_mut() {
                        flow.show_subscription(&provider, &url);
                    }
                }
                Err(error) => {
                    if let Some(Overlay::Login(flow)) = state.active_overlay_mut() {
                        flow.message = Some(t!("login.failed", detail = error).to_string());
                        flow.message_is_error = true;
                    }
                }
            }
            Vec::new()
        }
        EngineMessage::SubscriptionDone { provider, result } => {
            subscription_done(state, provider, result)
        }
        EngineMessage::CredentialStored { provider, result } => {
            credential_stored(state, provider, result)
        }
        EngineMessage::CredentialRemoved { provider, result } => {
            credential_removed(state, provider, result)
        }
        EngineMessage::ProvidersRefreshed(choices) => {
            state.providers = choices;
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn custom_provider_created(
    state: &mut AppState,
    provider: String,
    saved_path: String,
    result: Result<(), String>,
) -> Vec<Effect> {
    match result {
        Ok(()) => {
            let continuation = login_continuation(state);
            state.current_provider = provider.clone();
            if let Some(Overlay::ExtensionSetup(flow)) = state.active_overlay_mut() {
                flow.status_message = Some((
                    t!(
                        "login.custom_provider_saved",
                        provider = provider.as_str(),
                        path = saved_path.clone()
                    )
                    .to_string(),
                    false,
                ));
                flow.stage = crate::extension_setup::ExtensionSetupStage::Menu;
            } else {
                state.pop_overlay();
            }
            let notice = t!(
                "login.custom_provider_extension_saved",
                provider = provider.as_str(),
                path = saved_path
            )
            .to_string();
            state.set_toast(notice.clone(), ToastKind::Success);
            if let Some(session) = state.active_session_mut() {
                session.transcript.push_local_system(notice.clone());
            }
            let mut effects = vec![Effect::ReloadExtensions];
            apply_login_continuation(state, continuation, Some(notice), &mut effects);
            effects
        }
        Err(error) => {
            if let Some(Overlay::Login(flow)) = state.active_overlay_mut() {
                flow.message = Some(error);
                flow.message_is_error = true;
            } else {
                state.set_toast(error, ToastKind::Error);
            }
            Vec::new()
        }
    }
}

fn extension_ready(
    state: &mut AppState,
    name: String,
    result: Result<String, String>,
) -> Vec<Effect> {
    let success = result.is_ok();
    let message = match result {
        Ok(path) => t!("app.extension_ready", name = name, path = path).to_string(),
        Err(error) => t!("app.extension_failed", name = name, error = error).to_string(),
    };
    if let Some(Overlay::ExtensionSetup(flow)) = state.active_overlay_mut() {
        flow.status_message = Some((message.clone(), !success));
        flow.stage = crate::extension_setup::ExtensionSetupStage::Menu;
    } else if success {
        state.set_toast(message, ToastKind::Success);
    } else {
        state.set_toast(message, ToastKind::Error);
    }
    success
        .then_some(Effect::ReloadExtensions)
        .into_iter()
        .collect()
}

fn subscription_done(
    state: &mut AppState,
    provider: String,
    result: Result<(), String>,
) -> Vec<Effect> {
    let mut effects = Vec::new();
    match result {
        Ok(()) => {
            let continuation = login_continuation(state);
            state.current_provider = provider.clone();
            mark_provider_configured(state, &provider);
            effects.push(Effect::RefreshProviders);
            let notice = t!("login.signed_in", provider = provider.as_str()).to_string();
            match continuation {
                LoginContinuation::Close => {
                    if let Some(Overlay::Login(flow)) = state.active_overlay_mut() {
                        flow.message = Some(notice);
                        flow.message_is_error = false;
                    }
                }
                other => {
                    state.pop_overlay();
                    apply_login_continuation(state, other, Some(notice), &mut effects);
                }
            }
        }
        Err(error) => {
            if let Some(Overlay::Login(flow)) = state.active_overlay_mut() {
                flow.message = Some(t!("login.failed", detail = error).to_string());
                flow.message_is_error = true;
            }
        }
    }
    effects
}

fn credential_stored(
    state: &mut AppState,
    provider: String,
    result: Result<(), String>,
) -> Vec<Effect> {
    let mut effects = Vec::new();
    match result {
        Ok(()) => {
            let continuation = login_continuation(state);
            state.current_provider = provider.clone();
            mark_provider_configured(state, &provider);
            state.pop_overlay();
            let notice = t!("login.stored", provider = provider.as_str()).to_string();
            state.set_toast(notice.clone(), ToastKind::Success);
            effects.push(Effect::RefreshProviders);
            apply_login_continuation(state, continuation, Some(notice), &mut effects);
        }
        Err(error) => {
            if let Some(Overlay::Login(flow)) = state.active_overlay_mut() {
                flow.message = Some(t!("login.failed", detail = error).to_string());
                flow.message_is_error = true;
            } else {
                state.set_toast(error, ToastKind::Error);
            }
        }
    }
    effects
}

fn credential_removed(
    state: &mut AppState,
    provider: String,
    result: Result<(), String>,
) -> Vec<Effect> {
    let mut effects = Vec::new();
    match result {
        Ok(()) => {
            state.pop_overlay();
            state.set_toast(
                t!("login.removed", provider = provider.as_str()),
                ToastKind::Success,
            );
            effects.push(Effect::RefreshProviders);
        }
        Err(error) => {
            if let Some(Overlay::Login(flow)) = state.active_overlay_mut() {
                flow.message = Some(t!("login.failed", detail = error).to_string());
                flow.message_is_error = true;
            } else {
                state.set_toast(error, ToastKind::Error);
            }
        }
    }
    effects
}

pub fn provider_choices(
    declarations: &[lh_core::api::models::ProviderDeclaration],
) -> Vec<ProviderChoice> {
    let mut choices: Vec<ProviderChoice> = declarations
        .iter()
        .map(|declaration| ProviderChoice {
            id: declaration.id.clone(),
            method: declaration.auth.method_name().to_owned(),
            is_login: declaration.auth.is_login(),
            configured: declaration.auth.is_none(),
            auth_is_none: declaration.auth.is_none(),
        })
        .collect();
    choices.sort_by(|left, right| left.id.cmp(&right.id));
    choices
}

fn login_continuation(state: &AppState) -> LoginContinuation {
    match state.active_overlay() {
        Some(Overlay::Login(flow)) => flow.continuation.clone(),
        _ => LoginContinuation::Close,
    }
}

fn mark_provider_configured(state: &mut AppState, provider: &str) {
    if let Some(choice) = state.providers.iter_mut().find(|c| c.id == provider) {
        choice.configured = true;
    }
}

fn apply_login_continuation(
    state: &mut AppState,
    continuation: LoginContinuation,
    status_message: Option<String>,
    effects: &mut Vec<Effect>,
) {
    match continuation {
        LoginContinuation::Close => {}
        LoginContinuation::ReturnToConfig {
            route,
            scope,
            onboarding_entry_page,
        } => {
            effects.push(Effect::LoadConfig(Some(ConfigOpenTarget {
                route,
                scope,
                onboarding_entry_page,
                status_message,
            })));
        }
        LoginContinuation::ReturnToOnboarding => {
            if let Some(Overlay::Onboarding(mut flow)) = state.pop_overlay() {
                if let Some(message) = status_message {
                    flow.status_message = Some((message, false));
                }
                let message = flow.status_message.take().map(|(message, _)| message);
                flow.return_to_hub(1, message);
                effects.extend(overlay_input::maybe_load_onboarding_step_models(
                    state, &mut flow,
                ));
                state.push_overlay(Overlay::Onboarding(flow));
            }
        }
    }
}
