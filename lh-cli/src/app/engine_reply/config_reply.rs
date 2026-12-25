use rust_i18n::t;

use super::show_setup_error;
use crate::{
    app::{
        effect::Effect,
        state::{AppState, EngineMessage, Overlay, ToastKind},
    },
    config::{ConfigPageId, ConfigPane, ConfigRoute, ConfigSurface, has_two_panes},
};

pub(super) fn handle(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    match message {
        EngineMessage::ConfigLoaded { snapshot, target } => {
            if let Some(target) = target {
                let focus_rail = has_two_panes(state.width) && target.route == ConfigRoute::Hub;
                let route = if focus_rail {
                    ConfigRoute::Page(ConfigPageId::Models)
                } else {
                    target.route
                };
                let mut surface = ConfigSurface::at_route(*snapshot, target.scope, route);
                if focus_rail {
                    surface.pane = ConfigPane::Rail;
                }
                if let Some(message) = target.status_message {
                    surface.show_message(message);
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
                Ok(None) => {}
                Ok(Some(note)) => show_config_message(state, note, ToastKind::Info),
                Err(error) => {
                    let message = t!("config.write_failed", detail = error).to_string();
                    show_config_message(state, message.clone(), ToastKind::Error);
                    show_setup_error(state, message);
                }
            }
            vec![Effect::LoadConfig(None)]
        }
        EngineMessage::GrantRevoked(result) => {
            if let Err(error) = result {
                let message = t!("config.revoke_failed", detail = error).to_string();
                show_config_message(state, message, ToastKind::Error);
            }
            vec![Effect::LoadConfig(None)]
        }
        _ => Vec::new(),
    }
}

pub(in crate::app) fn show_config_message(state: &mut AppState, message: String, kind: ToastKind) {
    match state.active_overlay_mut() {
        Some(Overlay::Config(surface)) if matches!(kind, ToastKind::Error | ToastKind::Warning) => {
            surface.show_error(message);
        }
        Some(Overlay::Config(surface)) => surface.show_message(message),
        _ => state.set_toast(message, kind),
    }
}
