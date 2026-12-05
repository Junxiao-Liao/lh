use std::path::Path;

use lh_core::WriteScope;

use super::{
    background,
    state::{AppState, ToastKind},
};
use crate::{engine::now_ms, startup::Handles, theme};

#[cfg(feature = "bundled")]
fn is_bundled_variant() -> bool {
    true
}

#[cfg(not(feature = "bundled"))]
fn is_bundled_variant() -> bool {
    false
}

pub async fn write_config_key(
    writer: &mut lh_core::ConfigurationWriter,
    workspace_root: &Path,
    key: &str,
    value: &str,
    scope: WriteScope,
    now: lh_core::TimestampMs,
) -> Result<String, String> {
    if key == "theme" {
        theme::load_theme(workspace_root, value)?;
    }
    writer
        .set(key, value, scope, now)
        .await
        .map(|_| rust_i18n::t!("config.saved", key = key, scope = scope.as_str()).to_string())
        .map_err(|error| error.to_string())
}

pub fn refresh_theme_from_config(
    state: &mut AppState,
    workspace_root: &Path,
    configuration: &lh_core::Configuration,
) {
    let configured = theme::ThemeKey::resolve(configuration);
    let (new_theme, diagnostic) = theme::active_theme(workspace_root, &configured);
    state.theme = new_theme;
    if let Some(message) = diagnostic {
        state.set_toast(message, ToastKind::Warning);
    }
}

pub fn refresh_config_state(state: &mut AppState, handles: &mut Handles) {
    handles.sync_shared_configuration();
    let configuration = handles.writer().configuration().clone();
    let now = now_ms();
    for bridge in handles.bridges.values() {
        bridge.runner().observe_mode(now);
    }
    state.mode = lh_core::ApprovalModeKey::resolve(&configuration)
        .resolved_for_variant(is_bundled_variant())
        .as_str()
        .to_owned();
    state.reviewer_model =
        lh_core::ReviewerModelKey::resolve(&configuration).map(|r| r.as_str().to_owned());
    let primary_model = lh_core::ModelKey::resolve(&configuration).map(|r| r.as_str().to_owned());
    state.reviewer_model_configured = state.reviewer_model.is_some() || primary_model.is_some();
    state.edit_mode = lh_core::EditModeKey::resolve(&configuration)
        .as_str()
        .to_owned();
    state.edit_apply_model =
        lh_core::ApplyModelKey::resolve(&configuration).map(|r| r.as_str().to_owned());
    state.subagent_runner = configuration
        .resolved_text("subagents.backend")
        .unwrap_or("lh")
        .to_owned();
    state.subagent_general_enabled = lh_core::SubagentsGeneralEnabledKey::resolve(&configuration);
    let refreshed_exts =
        background::refresh_extension_summaries(&handles.loaded_extensions, &configuration);
    handles.loaded_extensions = refreshed_exts.clone();
    state.acp_agents = refreshed_exts
        .iter()
        .filter_map(|ext| ext.acp_agent.clone())
        .collect();
    state.extensions = refreshed_exts;
    let workspace_root = handles.workspace_root().to_path_buf();
    refresh_theme_from_config(state, &workspace_root, &configuration);
    state.notifications_enabled =
        crate::notifications::NotificationsEnabledKey::resolve(&configuration);
    state.keymap = crate::keymap::Keymap::defaults()
        .with_overrides(&crate::keymap::KeymapOverridesKey::resolve(&configuration));
    if let Some(reference) = lh_core::ModelKey::resolve(&configuration) {
        handles.default_model = Some(reference.as_str().to_owned());
    }
    let thinking = lh_core::ThinkingKey::resolve(&configuration).as_f64();
    handles.thinking = thinking;
    state.thinking = thinking;
    for bridge in handles.bridges.values() {
        bridge.runner().set_thinking(thinking);
    }
}
