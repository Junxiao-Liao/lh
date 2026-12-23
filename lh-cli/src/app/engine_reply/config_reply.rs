use rust_i18n::t;

use super::set_onboarding_status_message;
use crate::{
    app::{
        effect::Effect,
        state::{AppState, EngineMessage, Overlay, ToastKind},
    },
    config::{ConfigPageId, ConfigPane, ConfigRoute, ConfigSurface},
};

pub(super) fn handle(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    match message {
        EngineMessage::ConfigLoaded { snapshot, target } => {
            if let Some(target) = target {
                let focus_rail = state.width >= 100 && matches!(target.route, ConfigRoute::Hub);
                let route = if focus_rail {
                    ConfigRoute::Page(ConfigPageId::Models)
                } else {
                    target.route
                };
                let mut surface = ConfigSurface::at_route(
                    *snapshot,
                    target.scope,
                    route,
                    target.onboarding_entry_page,
                );
                if focus_rail {
                    surface.pane = ConfigPane::Rail;
                }
                if let Some(message) = target.status_message {
                    surface.message = Some(message);
                    surface.message_is_error = false;
                }
                if matches!(state.active_overlay(), Some(Overlay::Config(_))) {
                    state.replace_overlay(Overlay::Config(Box::new(surface)));
                } else {
                    state.push_overlay(Overlay::Config(Box::new(surface)));
                }
            } else if let Some(Overlay::Config(existing)) = state.active_overlay_mut() {
                existing.refresh(*snapshot);
            }
            Vec::new()
        }
        EngineMessage::ConfigWritten(result) => {
            match result {
                Ok(message) => {
                    if let Some(Overlay::Config(surface)) = state.active_overlay_mut() {
                        surface.message = Some(message.clone());
                        surface.message_is_error = false;
                    }
                    set_onboarding_status_message(state, message, false);
                }
                Err(error) => {
                    let message = t!("config.write_failed", detail = error.as_str()).to_string();
                    if let Some(Overlay::Config(surface)) = state.active_overlay_mut() {
                        surface.message = Some(message.clone());
                        surface.message_is_error = true;
                    } else {
                        state.set_toast(message.clone(), ToastKind::Error);
                    }
                    set_onboarding_status_message(state, message, true);
                }
            }
            vec![Effect::LoadConfig(None)]
        }
        EngineMessage::GrantRevoked(result) => {
            if let Some(Overlay::Config(surface)) = state.active_overlay_mut() {
                match result {
                    Ok(()) => {
                        surface.message = Some(t!("config.revoked").to_string());
                        surface.message_is_error = false;
                    }
                    Err(error) => {
                        surface.message =
                            Some(t!("config.revoke_failed", detail = error).to_string());
                        surface.message_is_error = true;
                    }
                }
            }
            vec![Effect::LoadConfig(None)]
        }
        _ => Vec::new(),
    }
}
