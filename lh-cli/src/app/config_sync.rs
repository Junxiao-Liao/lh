use std::path::Path;

use super::state::{AppState, ToastKind};
use crate::{engine::now_ms, startup::Handles, theme};

#[cfg(feature = "bundled")]
fn is_bundled_variant() -> bool {
    true
}

#[cfg(not(feature = "bundled"))]
fn is_bundled_variant() -> bool {
    false
}

pub(super) fn refresh_theme_from_config(
    state: &mut AppState,
    workspace_root: &Path,
    configuration: &lh_core::api::config::Configuration,
) {
    let configured = theme::ThemeKey::resolve(configuration);
    let (new_theme, diagnostic) = theme::active_theme(workspace_root, &configured);
    state.theme = new_theme;
    if let Some(message) = diagnostic {
        state.set_toast(message, ToastKind::Warning);
    }
}

pub(super) fn refresh_config_state(state: &mut AppState, handles: &mut Handles) {
    handles.sync_shared_configuration();
    let configuration = handles.writer().configuration().clone();
    let now = now_ms();
    for bridge in handles.bridges.values() {
        bridge.runner().observe_mode(now);
    }
    lh_core::api::tools::ApprovalModeKey::resolve(&configuration)
        .resolved_for_variant(is_bundled_variant())
        .as_str()
        .clone_into(&mut state.mode);
    state.reviewer_model = lh_core::api::tools::ReviewerModelKey::resolve(&configuration)
        .map(|r| r.as_str().to_owned());
    let primary_model =
        lh_core::api::models::ModelKey::resolve(&configuration).map(|r| r.as_str().to_owned());
    state.reviewer_model_configured = state.reviewer_model.is_some() || primary_model.is_some();
    lh_core::api::tools::EditModeKey::resolve(&configuration)
        .as_str()
        .clone_into(&mut state.edit_mode);
    state.edit_apply_model =
        lh_core::api::tools::ApplyModelKey::resolve(&configuration).map(|r| r.as_str().to_owned());
    state.subagent_general_enabled =
        lh_core::api::agents::SubagentsGeneralEnabledKey::resolve(&configuration);
    state.ultracode_keyword =
        lh_core::api::dynamic_workflows::UltracodeKeywordKey::resolve(&configuration);
    state.extensions.clone_from(&handles.loaded_extensions);
    let workspace_root = handles.workspace_root().to_path_buf();
    refresh_theme_from_config(state, &workspace_root, &configuration);
    state.keymap = crate::keymap::Keymap::defaults();
    if let Some(reference) = lh_core::api::models::ModelKey::resolve(&configuration) {
        handles.default_model = Some(reference.as_str().to_owned());
    }
    let thinking = lh_core::api::models::ThinkingKey::resolve(&configuration).as_f64();
    handles.thinking = thinking;
    state.thinking = thinking;
    for bridge in handles.bridges.values() {
        bridge.runner().set_thinking(thinking);
    }
}
