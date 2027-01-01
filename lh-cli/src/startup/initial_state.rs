use std::{collections::HashMap, path::Path};

use lh_core::api::config::Configuration;
use lh_core::api::skills::SkillCatalog;
use lh_core::api::tools::{ApplyModelKey, ApprovalModeKey, EditModeKey, ReviewerModelKey};
use lh_core::bootstrap;
use tokio::sync::mpsc;

use crate::{
    app::state::{AppState, EngineMessage, SessionState, Toast, ToastKind},
    engine::now_ms,
    keymap::Keymap,
    startup::ignored_settings::ignored_settings_notice,
    theme::{ThemeKey, active_theme},
};

pub(super) struct InitialStateInputs<'a> {
    pub(super) default_model: Option<&'a str>,
    pub(super) thinking: f64,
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
    let workspace_name = workspace_root.file_name().map_or_else(
        || "workspace".to_owned(),
        |name| name.to_string_lossy().to_string(),
    );
    let git_branch = read_git_branch(workspace_root);
    let (session_id, sessions) = initial_sessions_map(inputs.default_model);
    let toast = initial_toast(
        [ignored_settings_notice(configuration), theme_diagnostic],
        inputs.official_sync,
    );
    let (width, height) = crossterm::terminal::size().unwrap_or((80, 24));
    AppState {
        active_id: session_id,
        view_stack: Vec::new(),
        sessions,
        overlay_stack: Vec::new(),
        user_requests: crate::user_requests::UserRequests::default(),
        overlays_behind_child_view: Vec::new(),
        footer: crate::tasks::FooterState::new(),
        theme,
        keymap: Keymap::defaults(),
        width,
        height,
        running: true,
        toast,
        brief_mode: true,
        tick: 0,
        last_empty_esc_ms: None,
        last_ctrl_c_ms: None,
        drag_selection: None,
        screen_selection: None,
        hover_target: None,
        active_scrollbar_drag: None,
        mode,
        reviewer_model_configured,
        reviewer_model,
        edit_mode,
        edit_apply_model,
        subagent_general_enabled,
        ultracode_keyword: lh_core::api::dynamic_workflows::UltracodeKeywordKey::resolve(
            configuration,
        ),
        extensions: inputs.loaded_extensions,
        workspace_name,
        git_branch,
        providers: inputs.providers_choices,
        thinking: inputs.thinking,
        workspace_root: workspace_root.to_path_buf(),
        home: home.to_path_buf(),
        skills: SkillCatalog::default(),
        file_completion_request_id: 0,
        refreshed_ms: 0,
        child_view_generation: 0,
        leaving_asked_for: None,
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

fn initial_sessions_map(default_model: Option<&str>) -> (String, HashMap<String, SessionState>) {
    let session_id = lh_core::api::storage::SessionId::new_at(now_ms())
        .as_str()
        .to_owned();
    let model_label =
        default_model.map_or_else(|| rust_i18n::t!("app.no_model").to_string(), str::to_owned);
    let initial_session = SessionState::new(&session_id, &model_label);
    let sessions = HashMap::from([(session_id.clone(), initial_session)]);
    (session_id, sessions)
}

fn initial_toast(
    settings_problems: [Option<String>; 2],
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
    let notices = settings_problems
        .into_iter()
        .chain([skipped_toast])
        .flatten()
        .collect::<Vec<_>>();
    (!notices.is_empty()).then(|| Toast::readable(notices.join("\n"), ToastKind::Warning))
}

#[cfg(feature = "bundled")]
fn is_bundled_variant() -> bool {
    true
}

#[cfg(not(feature = "bundled"))]
fn is_bundled_variant() -> bool {
    false
}

pub fn summarize_extensions(
    loaded: &lh_core::api::extensions::LoadedExtensions,
    home: &Path,
) -> Vec<crate::config::ExtensionSummary> {
    let left_out_of_updates = crate::ext::directories_left_out_of_updates(home);
    let mut items: Vec<crate::config::ExtensionSummary> = loaded
        .extensions
        .iter()
        .map(|extension| {
            crate::config::ExtensionSummary::from_loaded(
                extension,
                left_out_of_updates.contains(&extension.directory),
            )
        })
        .collect();
    items.sort_by(|a, b| a.name.cmp(&b.name));
    items
}

fn read_git_branch(workspace_root: &Path) -> Option<String> {
    let head_path = find_git_head(workspace_root)?;
    let contents = std::fs::read_to_string(head_path).ok()?;
    let trimmed = contents.trim();
    if let Some(reference) = trimmed.strip_prefix("ref: ") {
        let branch = reference
            .strip_prefix("refs/heads/")
            .unwrap_or(reference)
            .trim();
        return (!branch.is_empty()).then(|| branch.to_owned());
    }
    if trimmed.len() >= 7 && trimmed.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return trimmed.get(..7).map(str::to_owned);
    }
    None
}

fn find_git_head(start: &Path) -> Option<std::path::PathBuf> {
    for directory in start.ancestors() {
        let dot_git = directory.join(".git");
        if dot_git.is_dir() {
            let head = dot_git.join("HEAD");
            return head.is_file().then_some(head);
        }
        if dot_git.is_file() {
            let marker = std::fs::read_to_string(&dot_git).ok()?;
            let raw_dir = marker.trim().strip_prefix("gitdir:")?.trim();
            if raw_dir.is_empty() {
                return None;
            }
            let git_dir = Path::new(raw_dir);
            let resolved = if git_dir.is_absolute() {
                git_dir.to_path_buf()
            } else {
                directory.join(git_dir)
            };
            let head = resolved.join("HEAD");
            return head.is_file().then_some(head);
        }
    }
    None
}
