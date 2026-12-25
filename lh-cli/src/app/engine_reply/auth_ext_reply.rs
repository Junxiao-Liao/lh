use rust_i18n::t;

use crate::{
    app::{
        effect::Effect,
        state::{AppState, EngineMessage, Overlay, ToastKind},
    },
    extension_setup::ExtensionSetupStage,
    login::{LoginContinuation, ProviderConnection},
    onboarding::SetupItem,
};

pub(super) fn handle(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    match message {
        EngineMessage::CustomProviderCreated {
            provider,
            saved_path,
            result,
        } => custom_provider_created(state, &provider, &saved_path, result),
        EngineMessage::StarterExtensionCreated { name, result }
        | EngineMessage::ExtensionInstalled { name, result } => {
            extension_ready(state, &name, result)
        }
        EngineMessage::SubscriptionUrl { provider, url } => {
            match (url, state.active_overlay_mut()) {
                (Ok(url), Some(Overlay::Login(flow))) => flow.show_subscription(&provider, &url),
                (Err(error), Some(Overlay::Login(flow))) => {
                    flow.show_error(t!("login.failed", detail = error).to_string());
                }
                _ => {}
            }
            Vec::new()
        }
        EngineMessage::SubscriptionDone { provider, result } => {
            let notice = t!("login.signed_in", provider = provider).to_string();
            provider_connected(state, &provider, notice, result)
        }
        EngineMessage::CredentialStored { provider, result } => {
            let notice = t!("login.stored", provider = provider).to_string();
            provider_connected(state, &provider, notice, result)
        }
        EngineMessage::CredentialRemoved { provider, result } => {
            credential_removed(state, &provider, result)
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
    provider: &str,
    saved_path: &str,
    result: Result<(), String>,
) -> Vec<Effect> {
    match result {
        Ok(()) => {
            let notice = t!(
                "login.custom_provider_saved",
                provider = provider,
                path = saved_path
            )
            .to_string();
            state.set_toast(notice, ToastKind::Success);
            if let Some(Overlay::ExtensionSetup(flow)) = state.active_overlay_mut() {
                flow.stage = ExtensionSetupStage::Menu;
            }
            let continuation = close_login(state);
            let mut effects = vec![Effect::ReloadExtensions];
            effects.extend(continue_after_login(state, continuation));
            effects
        }
        Err(error) => {
            show_login_error(state, error);
            Vec::new()
        }
    }
}

fn extension_ready(
    state: &mut AppState,
    name: &str,
    result: Result<String, String>,
) -> Vec<Effect> {
    let success = result.is_ok();
    let message = match result {
        Ok(path) => t!("app.extension_ready", name = name, path = path).to_string(),
        Err(error) => t!("app.extension_failed", name = name, error = error).to_string(),
    };
    if let Some(Overlay::ExtensionSetup(flow)) = state.active_overlay_mut() {
        flow.status_message = Some((message, !success));
        flow.stage = ExtensionSetupStage::Menu;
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

fn provider_connected(
    state: &mut AppState,
    provider: &str,
    notice: String,
    result: Result<(), String>,
) -> Vec<Effect> {
    if let Err(error) = result {
        show_login_error(state, t!("login.failed", detail = error).to_string());
        return Vec::new();
    }
    if let Some(choice) = state
        .providers
        .iter_mut()
        .find(|choice| choice.id == provider)
    {
        choice.connection = ProviderConnection::Saved;
    }
    state.set_toast(notice, ToastKind::Success);
    let continuation = close_login(state);
    let mut effects = vec![Effect::RefreshProviders];
    effects.extend(continue_after_login(state, continuation));
    effects
}

fn credential_removed(
    state: &mut AppState,
    provider: &str,
    result: Result<(), String>,
) -> Vec<Effect> {
    match result {
        Ok(()) => {
            close_login(state);
            state.set_toast(t!("login.removed", provider = provider), ToastKind::Success);
            vec![Effect::RefreshProviders]
        }
        Err(error) => {
            show_login_error(state, t!("login.failed", detail = error).to_string());
            Vec::new()
        }
    }
}

fn show_login_error(state: &mut AppState, error: String) {
    match state.active_overlay_mut() {
        Some(Overlay::Login(flow)) => flow.show_error(error),
        _ => state.set_toast(error, ToastKind::Error),
    }
}

fn close_login(state: &mut AppState) -> LoginContinuation {
    match state.pop_overlay() {
        Some(Overlay::Login(flow)) => flow.continuation,
        other => {
            other
                .into_iter()
                .for_each(|overlay| state.push_overlay(overlay));
            LoginContinuation::Close
        }
    }
}

fn continue_after_login(state: &mut AppState, continuation: LoginContinuation) -> Vec<Effect> {
    match continuation {
        LoginContinuation::Close => Vec::new(),
        LoginContinuation::ReturnToOnboarding => {
            let missing = state.setup_values().first_missing();
            if let Some(flow) = state.find_onboarding_mut() {
                flow.selected = missing.unwrap_or(SetupItem::Start);
            }
            Vec::new()
        }
    }
}
