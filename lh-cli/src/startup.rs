use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

use lh_core::{
    ApplyModelKey, ApprovalModeKey, AutoStudyStore, ConfigurationWriter, CredentialStore,
    EditModeKey, FailClosedTrust, KeyEntry, ModelKey, ModelProtocolStore, ModelReference,
    ModelReviewer, OpenAiLogin, ProviderSet, ReviewerEffortKey, ReviewerModelKey, SessionId,
    SharedConfiguration, SkillCatalog, ThinkingKey, ToolRegistry, bootstrap,
};
use tokio::sync::mpsc;

use crate::{
    app::{
        background::resolve_provider_choices,
        state::{AppState, EngineMessage, SessionState, Toast, ToastKind},
    },
    approval::InteractiveAnswerer,
    config::ScopePolicy,
    engine::{ChannelEventSink, SessionBridge, now_ms},
    keymap::{Keymap, KeymapOverridesKey},
    notifications::NotificationsEnabledKey,
    paths,
    question::InteractiveAsker,
    theme::{ThemeKey, active_theme},
};

pub struct PendingSessionOpen {
    pub workspace_root: PathBuf,
    pub project: bootstrap::ProjectDatabase,
    pub session_id: SessionId,
    pub capabilities: lh_core::SessionCapabilities,
    pub engine_tx: mpsc::UnboundedSender<EngineMessage>,
}

pub struct ReloadReport {
    pub extension_count: usize,
    pub provider_count: usize,
    pub errors: Vec<String>,
    pub provider_choices: Vec<crate::login::ProviderChoice>,
}

pub struct Handles {
    pub runtime: bootstrap::WorkspaceRuntime,
    pub current_dir: PathBuf,
    pub explicit_extensions: Vec<PathBuf>,
    pub auto_study: AutoStudyStore,
    pub bridges: HashMap<String, SessionBridge>,
    pub engine_tx: mpsc::UnboundedSender<EngineMessage>,
    pub default_model: Option<String>,
    pub thinking: f64,
    pub extension_config_keys: Vec<String>,
    pub loaded_extensions: Vec<crate::config::ExtensionSummary>,
    pub file_completion_job: Option<tokio_util::sync::CancellationToken>,
}

impl Handles {
    pub fn workspace_root(&self) -> &std::path::Path {
        self.runtime.workspace_root()
    }

    pub fn home(&self) -> &std::path::Path {
        self.runtime.home()
    }

    pub fn project(&self) -> &bootstrap::ProjectDatabase {
        self.runtime.project()
    }

    pub fn user(&self) -> &bootstrap::UserDatabase {
        self.runtime.user()
    }

    pub fn writer(&self) -> &ConfigurationWriter {
        self.runtime.configuration()
    }

    pub fn writer_mut(&mut self) -> &mut ConfigurationWriter {
        self.runtime.configuration_mut()
    }

    pub fn shared_configuration(&self) -> SharedConfiguration {
        self.runtime.shared_configuration()
    }

    pub fn sync_shared_configuration(&self) {
        self.runtime.sync_shared_configuration();
    }

    pub fn project_grants(&self) -> &lh_core::ProjectGrantStore {
        self.runtime.project_grants()
    }

    pub fn project_trust(&self) -> &lh_core::TrustStore {
        self.runtime.trust_store()
    }

    pub fn model_protocols(&self) -> &ModelProtocolStore {
        self.runtime.protocol_store()
    }

    pub fn credentials(&self) -> &CredentialStore {
        self.runtime.credentials()
    }

    pub fn catalog(&self) -> &lh_core::CatalogFetcher {
        self.runtime.catalog_fetcher()
    }

    pub fn catalog_store(&self) -> &lh_core::CatalogStore {
        self.runtime.catalog_store()
    }

    pub fn login(&self) -> &OpenAiLogin {
        self.runtime.openai_login()
    }

    pub fn providers(&self) -> &ProviderSet {
        self.runtime.providers()
    }

    pub fn prepare_open_session(&self, id: &str) -> Result<PendingSessionOpen, String> {
        let session_id = SessionId::new(id).map_err(|error| error.to_string())?;
        let model = self
            .default_model
            .clone()
            .ok_or_else(|| "no model configured; use /login then /model".to_owned())?;
        let capabilities = self.capabilities(&session_id, &model)?;
        Ok(PendingSessionOpen {
            workspace_root: self.workspace_root().to_path_buf(),
            project: self.project().clone(),
            session_id,
            capabilities,
            engine_tx: self.engine_tx.clone(),
        })
    }

    pub async fn open_session(&mut self, id: &str) -> Result<(), String> {
        if self.bridges.contains_key(id) {
            return Ok(());
        }
        let pending = self.prepare_open_session(id)?;
        let bridge = SessionBridge::open(
            &pending.workspace_root,
            pending.project,
            &pending.session_id,
            pending.capabilities,
            pending.engine_tx,
        )
        .await?;
        self.bridges.insert(id.to_owned(), bridge);
        Ok(())
    }

    pub async fn reload_extensions(&mut self) -> Result<ReloadReport, String> {
        let runtime = bootstrap::WorkspaceRuntime::open(
            self.workspace_root().to_path_buf(),
            self.home().to_path_buf(),
            &self.explicit_extensions,
            frontend_config_keys(),
            &FailClosedTrust,
            Arc::new(AtomicBool::new(false)),
            now_ms(),
        )
        .await
        .map_err(|error| error.to_string())?;

        let extension_count = runtime.extensions().extensions.len();
        let mut errors: Vec<String> = runtime
            .extensions()
            .errors
            .iter()
            .map(ToString::to_string)
            .collect();
        errors.extend(runtime.provider_errors().iter().map(ToString::to_string));

        let extension_config_keys: Vec<String> = bootstrap::extension_config_keys(runtime.extensions())
            .iter()
            .map(|entry| entry.name().to_owned())
            .collect();
        let loaded_extensions =
            summarize_extensions(runtime.extensions(), runtime.configuration().configuration());

        self.runtime = runtime;
        self.extension_config_keys = extension_config_keys;
        self.loaded_extensions = loaded_extensions;

        for (_, bridge) in self.bridges.drain() {
            bridge.close().await;
        }

        let declarations: Vec<lh_core::ProviderDeclaration> =
            self.providers().declarations().cloned().collect();
        let provider_count = declarations.len();
        let provider_choices = resolve_provider_choices(&declarations, self.credentials()).await;
        Ok(ReloadReport {
            extension_count,
            provider_count,
            errors,
            provider_choices,
        })
    }

    fn capabilities(
        &self,
        id: &SessionId,
        model: &str,
    ) -> Result<lh_core::SessionCapabilities, String> {
        let reference =
            ModelReference::parse(model).ok_or_else(|| format!("invalid model {model}"))?;
        let factory = self.runtime.provider_factory();
        let resolved = factory
            .resolve(&reference)
            .map_err(|error| error.to_string())?;
        let provider = resolved.provider;
        let tools = ToolRegistry::new();
        let configuration = self.writer().configuration();
        let reviewer_reference =
            ReviewerModelKey::resolve(configuration).unwrap_or_else(|| reference.clone());
        let reviewer_provider = if reviewer_reference == reference {
            Arc::clone(&provider)
        } else {
            factory
                .resolve(&reviewer_reference)
                .map_err(|error| error.to_string())?
                .provider
        };
        let reviewer = ModelReviewer::new(
            reviewer_provider,
            reviewer_reference.as_str(),
            ReviewerEffortKey::resolve(configuration).as_f64(),
        );
        let apply = match ApplyModelKey::resolve(configuration) {
            Some(apply_ref) => {
                let apply_provider = factory
                    .resolve(&apply_ref)
                    .map_err(|error| error.to_string())?
                    .provider;
                (Some(apply_provider), Some(apply_ref.as_str().to_owned()))
            }
            None => (None, None),
        };
        Ok(lh_core::SessionCapabilities {
            provider,
            reviewer: Arc::new(reviewer),
            answerer: Arc::new(InteractiveAnswerer::new(self.engine_tx.clone())),
            asker: Arc::new(InteractiveAsker::new(self.engine_tx.clone())),
            tools,
            extensions: Some(lh_core::ExtensionRequest {
                home: self.home().to_path_buf(),
                explicit_paths: self.explicit_extensions.clone(),
                trust: Arc::new(crate::engine::InteractiveTrustDecider {
                    engine_tx: self.engine_tx.clone(),
                }),
            }),
            current_dir: Some(self.current_dir.clone()),
            events: Arc::new(ChannelEventSink::new(id.as_str(), self.engine_tx.clone())),
            model: model.to_owned(),
            thinking: self.thinking,
            configuration: self.shared_configuration(),
            catalog: self.catalog_store().clone(),
            apply_provider: apply.0,
            apply_model: apply.1,
            provider_factory: Some(factory.clone()),
        })
    }
}

pub async fn initialize(
    engine_tx: mpsc::UnboundedSender<EngineMessage>,
    explicit_extensions: Vec<PathBuf>,
    alt_screen: bool,
) -> Result<(AppState, Handles), String> {
    let start = std::env::current_dir().map_err(|error| error.to_string())?;
    let workspace_root =
        lh_core::resolve_workspace_root(&start).map_err(|error| error.to_string())?;
    lh_core::ensure_state_tree(&workspace_root).map_err(|error| error.to_string())?;
    let home = paths::home();
    let official_sync = crate::ext::ensure_auto_installed(&home).ok();

    let runtime = bootstrap::WorkspaceRuntime::open(
        workspace_root.clone(),
        home.clone(),
        &explicit_extensions,
        frontend_config_keys(),
        &FailClosedTrust,
        Arc::new(AtomicBool::new(false)),
        now_ms(),
    )
    .await
    .map_err(|error| error.to_string())?;

    let extension_config_keys: Vec<String> = bootstrap::extension_config_keys(runtime.extensions())
        .iter()
        .map(|entry| entry.name().to_owned())
        .collect();
    let configuration = runtime.configuration().configuration();
    let loaded_extensions = summarize_extensions(runtime.extensions(), configuration);
    let acp_agents: Vec<crate::config::AcpAgentSummary> = loaded_extensions
        .iter()
        .filter_map(|ext| ext.acp_agent.clone())
        .collect();
    let default_model =
        ModelKey::resolve(configuration).map(|reference| reference.as_str().to_owned());
    let thinking = ThinkingKey::resolve(configuration).as_f64();
    let mode = ApprovalModeKey::resolve(configuration)
        .resolved_for_variant(is_bundled_variant())
        .as_str()
        .to_owned();
    let reviewer_model = ReviewerModelKey::resolve(configuration).map(|r| r.as_str().to_owned());
    let reviewer_model_configured = reviewer_model.is_some() || default_model.is_some();
    let edit_mode = EditModeKey::resolve(configuration).as_str().to_owned();
    let edit_apply_model = ApplyModelKey::resolve(configuration).map(|r| r.as_str().to_owned());
    let subagent_runner = configuration
        .resolved_text("subagents.backend")
        .unwrap_or("lh")
        .to_owned();
    let subagent_general_enabled = lh_core::SubagentsGeneralEnabledKey::resolve(configuration);
    let (theme, theme_diagnostic) = active_theme(&workspace_root, &ThemeKey::resolve(configuration));
    let keymap = Keymap::defaults().with_overrides(&KeymapOverridesKey::resolve(configuration));
    let notifications_enabled = NotificationsEnabledKey::resolve(configuration);

    let auto_study_store = runtime.auto_study_store();
    let declarations: Vec<lh_core::ProviderDeclaration> =
        runtime.providers().declarations().cloned().collect();
    let (auto_study_result, initial_ctx_window, providers_choices) = tokio::join!(
        auto_study_store.read(),
        async {
            match default_model.as_deref() {
                Some(reference) => lookup_cached_window(runtime.catalog_store(), reference).await,
                None => None,
            }
        },
        resolve_provider_choices(&declarations, runtime.credentials()),
    );
    let auto_study = auto_study_result.map_err(|error| error.to_string())?;

    let current_provider = default_model
        .as_deref()
        .and_then(|model| model.split('/').next())
        .or_else(|| providers_choices.first().map(|choice| choice.id.as_str()))
        .unwrap_or("")
        .to_owned();
    let workspace_name = workspace_root
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "workspace".to_owned());

    let session_id = format!("s-{}", now_ms().0);
    let model_label = default_model
        .clone()
        .unwrap_or_else(|| "no model".to_owned());
    let mut tabs = crate::sessions::Tabs::new();
    tabs.open(&session_id, "");
    let mut sessions = HashMap::new();
    let mut initial_session = SessionState::new(&session_id, &model_label);
    initial_session.ctx_window = initial_ctx_window;
    sessions.insert(session_id.clone(), initial_session);

    let skipped_toast = official_sync
        .filter(|report| !report.skipped_modified.is_empty())
        .map(|report| {
            format!(
                "skipped updating modified official extensions: {} (move edits to extensions-overrides/)",
                report.skipped_modified.join(", ")
            )
        });
    let toast = theme_diagnostic
        .or(skipped_toast)
        .map(|message| Toast::temporary(message, ToastKind::Warning, 6000));

    let (width, height) = crossterm::terminal::size().unwrap_or((80, 24));

    let skills_root = workspace_root.clone();
    let skills_dir = start.clone();
    let skills_home = home.clone();
    let skills_tx = engine_tx.clone();
    tokio::task::spawn_blocking(move || {
        let skills = bootstrap::discover_skills(&skills_root, Some(&skills_dir), Some(&skills_home));
        let _ = skills_tx.send(EngineMessage::SkillsLoaded(skills));
    });

    let state = AppState {
        tabs,
        sessions,
        overlay_stack: Vec::new(),
        pending_approvals: std::collections::VecDeque::new(),
        pending_questions: std::collections::VecDeque::new(),
        footer: crate::tasks::FooterState::new(),
        theme,
        keymap,
        notifications_enabled,
        terminal_focused: true,
        width,
        height,
        running: true,
        toast,
        brief_mode: true,
        copy_mode: false,
        alt_screen,
        tick: 0,
        last_notification_ms: None,
        last_empty_esc_ms: None,
        last_ctrl_c_ms: None,
        drag_selection: None,
        screen_selection: None,
        hover_target: None,
        active_scrollbar_drag: None,
        scope_policy: ScopePolicy::new(),
        mode,
        study: crate::modes::StudyPhase::Idle,
        auto_study,
        reviewer_model_configured,
        reviewer_model,
        edit_mode,
        edit_apply_model,
        subagent_runner,
        subagent_general_enabled,
        acp_agents,
        extensions: loaded_extensions.clone(),
        workspace_name,
        providers: providers_choices,
        current_provider,
        thinking,
        workspace_root,
        home,
        skills: SkillCatalog::default(),
        file_completion_request_id: 0,
    };

    let handles = Handles {
        runtime,
        current_dir: start,
        explicit_extensions,
        auto_study: auto_study_store,
        bridges: HashMap::new(),
        engine_tx,
        default_model,
        thinking,
        extension_config_keys,
        loaded_extensions,
        file_completion_job: None,
    };
    Ok((state, handles))
}

fn frontend_config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<KeymapOverridesKey>(),
        KeyEntry::of::<ThemeKey>(),
        KeyEntry::of::<NotificationsEnabledKey>(),
    ]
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
    catalog_store: &lh_core::CatalogStore,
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
    loaded: &lh_core::LoadedExtensions,
    configuration: &lh_core::Configuration,
) -> Vec<crate::config::ExtensionSummary> {
    let mut items: Vec<crate::config::ExtensionSummary> = loaded
        .extensions
        .iter()
        .map(|ext| crate::config::ExtensionSummary::from_loaded(ext, configuration))
        .collect();
    items.sort_by(|a, b| a.name.cmp(&b.name));
    items
}
