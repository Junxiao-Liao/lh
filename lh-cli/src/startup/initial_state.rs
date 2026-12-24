use std::{collections::HashMap, path::Path};

use lh_core::api::config::Configuration;
use lh_core::api::skills::SkillCatalog;
use lh_core::api::tools::{ApplyModelKey, ApprovalModeKey, EditModeKey, ReviewerModelKey};
use lh_core::bootstrap;
use tokio::sync::mpsc;

use crate::{
    app::state::{AppState, EngineMessage, SessionState, Toast, ToastKind},
    config::ScopePolicy,
    engine::now_ms,
    keymap::Keymap,
    theme::{ThemeKey, active_theme},
};

pub(super) struct InitialStateInputs<'a> {
    pub(super) default_model: Option<&'a str>,
    pub(super) thinking: f64,
    pub(super) alt_screen: bool,
    pub(super) initial_ctx_window: Option<u64>,
    pub(super) providers_choices: Vec<crate::login::ProviderChoice>,
    pub(super) loaded_extensions: Vec<crate::config::ExtensionSummary>,
    pub(super) official_sync: Option<crate::ext::OfficialSyncReport>,
}

pub(super) fn build_initial_state(
    configuration: &Configuration,
    workspace_root: &Path,
    home: &Path,
    start: &Path,
    engine_tx: &mpsc::UnboundedSender<EngineMessage>,
    inputs: InitialStateInputs<'_>,
) -> AppState {
    spawn_skill_discovery(workspace_root, start, home, engine_tx);
    let mode = ApprovalModeKey::resolve(configuration)
        .resolved_for_variant(is_bundled_variant())
        .as_str()
        .to_owned();
    let reviewer_model = ReviewerModelKey::resolve(configuration).map(|r| r.as_str().to_owned());
    let reviewer_model_configured = reviewer_model.is_some() || inputs.default_model.is_some();
    let edit_mode = EditModeKey::resolve(configuration).as_str().to_owned();
    let edit_apply_model = ApplyModelKey::resolve(configuration).map(|r| r.as_str().to_owned());
    let subagent_general_enabled =
        lh_core::api::agents::SubagentsGeneralEnabledKey::resolve(configuration);
    let (theme, theme_diagnostic) = active_theme(workspace_root, &ThemeKey::resolve(configuration));
    let current_provider =
        resolve_current_provider(inputs.default_model, &inputs.providers_choices);
    let workspace_name = workspace_root.file_name().map_or_else(
        || "workspace".to_owned(),
        |name| name.to_string_lossy().to_string(),
    );
    let (session_id, sessions) =
        initial_sessions_map(inputs.default_model, inputs.initial_ctx_window);
    let toast = initial_toast(theme_diagnostic, inputs.official_sync);
    let (width, height) = crossterm::terminal::size().unwrap_or((80, 24));
    AppState {
        active_id: session_id,
        view_stack: Vec::new(),
        sessions,
        overlay_stack: Vec::new(),
        pending_approvals: std::collections::VecDeque::new(),
        pending_questions: std::collections::VecDeque::new(),
        footer: crate::tasks::FooterState::new(),
        theme,
        keymap: Keymap::defaults(),
        width,
        height,
        running: true,
        toast,
        brief_mode: true,
        alt_screen: inputs.alt_screen,
        tick: 0,
        last_empty_esc_ms: None,
        last_ctrl_c_ms: None,
        drag_selection: None,
        screen_selection: None,
        hover_target: None,
        active_scrollbar_drag: None,
        scope_policy: ScopePolicy::new(),
        mode,
        reviewer_model_configured,
        reviewer_model,
        edit_mode,
        edit_apply_model,
        subagent_general_enabled,
        extensions: inputs.loaded_extensions,
        workspace_name,
        providers: inputs.providers_choices,
        current_provider,
        thinking: inputs.thinking,
        workspace_root: workspace_root.to_path_buf(),
        home: home.to_path_buf(),
        skills: SkillCatalog::default(),
        file_completion_request_id: 0,
        child_view_refreshed_ms: 0,
        child_view_generation: 0,
    }
}

fn spawn_skill_discovery(
    workspace_root: &Path,
    start: &Path,
    home: &Path,
    engine_tx: &mpsc::UnboundedSender<EngineMessage>,
) {
    let skills_root = workspace_root.to_path_buf();
    let skills_dir = start.to_path_buf();
    let skills_home = home.to_path_buf();
    let skills_tx = engine_tx.clone();
    tokio::task::spawn_blocking(move || {
        let skills =
            bootstrap::discover_skills(&skills_root, Some(&skills_dir), Some(&skills_home));
        let _ = skills_tx.send(EngineMessage::SkillsLoaded(skills));
    });
}

fn resolve_current_provider(
    default_model: Option<&str>,
    providers_choices: &[crate::login::ProviderChoice],
) -> String {
    default_model
        .and_then(|model| model.split('/').next())
        .or_else(|| providers_choices.first().map(|choice| choice.id.as_str()))
        .unwrap_or("")
        .to_owned()
}

fn initial_sessions_map(
    default_model: Option<&str>,
    initial_ctx_window: Option<u64>,
) -> (String, HashMap<String, SessionState>) {
    let session_id = format!("s-{}", now_ms().0);
    let model_label =
        default_model.map_or_else(|| rust_i18n::t!("app.no_model").to_string(), str::to_owned);
    let mut sessions = HashMap::new();
    let mut initial_session = SessionState::new(&session_id, &model_label);
    initial_session.ctx_window = initial_ctx_window;
    sessions.insert(session_id.clone(), initial_session);
    (session_id, sessions)
}

fn initial_toast(
    theme_diagnostic: Option<String>,
    official_sync: Option<crate::ext::OfficialSyncReport>,
) -> Option<Toast> {
    let skipped_toast = official_sync
        .filter(|report| !report.skipped_modified.is_empty())
        .map(|report| {
            rust_i18n::t!(
                "app.official_extensions_skipped",
                names = report.skipped_modified.join(", ")
            )
            .to_string()
        });
    theme_diagnostic
        .or(skipped_toast)
        .map(|message| Toast::temporary(message, ToastKind::Warning, 6000))
}

#[cfg(feature = "bundled")]
fn is_bundled_variant() -> bool {
    true
}

#[cfg(not(feature = "bundled"))]
fn is_bundled_variant() -> bool {
    false
}

pub async fn lookup_cached_window(
    catalog_store: &lh_core::api::models::CatalogStore,
    reference: &str,
) -> Option<u64> {
    let (provider_id, model_id) = reference.split_once('/')?;
    let cached = catalog_store.read(provider_id).await.ok()??;
    cached
        .entries
        .iter()
        .find(|entry| entry.id == model_id)
        .and_then(|entry| entry.context_window)
}

pub fn summarize_extensions(
    loaded: &lh_core::api::extensions::LoadedExtensions,
) -> Vec<crate::config::ExtensionSummary> {
    let mut items: Vec<crate::config::ExtensionSummary> = loaded
        .extensions
        .iter()
        .map(crate::config::ExtensionSummary::from_loaded)
        .collect();
    items.sort_by(|a, b| a.name.cmp(&b.name));
    items
}
