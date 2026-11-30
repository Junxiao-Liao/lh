use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

use lh_core::{
    ApplyModelKey, ApprovalModeKey, AutoStudyStore, ConfigurationWriter, CredentialStore,
    EditModeKey, FailClosedTrust, KeyEntry, ModelKey, ModelReference, ModelReviewer, OpenAiLogin,
    ProviderSet, QuestionAsker, ReviewerEffortKey, ReviewerModelKey, SessionId,
    SharedConfiguration, ThinkingKey, ToolRegistry, UnavailableAsker, bootstrap,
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
    pub workspace_root: PathBuf,
    pub home: PathBuf,
    pub explicit_extensions: Vec<PathBuf>,
    pub project: bootstrap::ProjectDatabase,
    pub user: bootstrap::UserDatabase,
    pub writer: ConfigurationWriter,
    pub auto_study: AutoStudyStore,
    pub project_grants: lh_core::ProjectGrantStore,
    pub project_trust: lh_core::TrustStore,
    pub credentials: CredentialStore,
    pub catalog: lh_core::CatalogFetcher,
    pub catalog_store: lh_core::CatalogStore,
    pub login: OpenAiLogin,
    pub providers: ProviderSet,
    pub bridges: HashMap<String, SessionBridge>,
    pub engine_tx: mpsc::UnboundedSender<EngineMessage>,
    pub default_model: Option<String>,
    pub thinking: f64,
    pub shared_configuration: SharedConfiguration,
    pub extension_config_keys: Vec<String>,
    pub loaded_extensions: Vec<crate::config::ExtensionSummary>,
    pub file_completion_job: Option<tokio_util::sync::CancellationToken>,
}

impl Handles {
    pub fn prepare_open_session(&self, id: &str) -> Result<PendingSessionOpen, String> {
        let session_id = SessionId::new(id).map_err(|error| error.to_string())?;
        let model = self
            .default_model
            .clone()
            .ok_or_else(|| "no model configured; use /login then /model".to_owned())?;
        let capabilities = self.capabilities(&session_id, &model)?;
        Ok(PendingSessionOpen {
            workspace_root: self.workspace_root.clone(),
            project: self.project.clone(),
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
        let extensions = bootstrap::load_extensions(
            &self.workspace_root,
            &self.home,
            &self.project,
            &self.explicit_extensions,
            &FailClosedTrust,
            Arc::new(AtomicBool::new(false)),
            now_ms(),
        )
        .await;
        let extension_count = extensions.extensions.len();
        let mut errors: Vec<String> = extensions
            .errors
            .iter()
            .map(ToString::to_string)
            .collect();
        let (providers, provider_errors) = bootstrap::build_provider_set(&extensions);
        errors.extend(provider_errors.into_iter().map(|error| error.to_string()));
        let catalog = bootstrap::build_catalog_fetcher(&self.user, &extensions);

        let ext_entries = bootstrap::extension_config_keys(&extensions);
        let extension_config_keys: Vec<String> = ext_entries
            .iter()
            .map(|entry| entry.name().to_owned())
            .collect();
        let mut frontend_keys = vec![
            KeyEntry::of::<KeymapOverridesKey>(),
            KeyEntry::of::<ThemeKey>(),
            KeyEntry::of::<NotificationsEnabledKey>(),
        ];
        frontend_keys.extend(ext_entries);
        let writer = bootstrap::open_configuration_writer(
            self.project.clone(),
            self.user.clone(),
            frontend_keys,
        )
        .await
        .map_err(|error| error.to_string())?;
        let loaded_extensions = summarize_extensions(&extensions, writer.configuration());
        self.shared_configuration
            .replace(writer.configuration().clone());
        self.writer = writer;
        self.providers = providers;
        self.catalog = catalog;
        self.extension_config_keys = extension_config_keys;
        self.loaded_extensions = loaded_extensions;

        for (_, bridge) in self.bridges.drain() {
            bridge.close().await;
        }

        let declarations: Vec<lh_core::ProviderDeclaration> =
            self.providers.declarations().cloned().collect();
        let provider_count = declarations.len();
        let provider_choices = resolve_provider_choices(&declarations, &self.credentials).await;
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
        let (declaration, _model_id) = self
            .providers
            .resolve_model(&reference)
            .map_err(|error| error.to_string())?;
        let provider = bootstrap::build_provider(
            declaration.clone(),
            self.credentials.clone(),
            self.catalog.clone(),
            self.login.clone(),
        )
        .map_err(|error| error.to_string())?;
        let tools = ToolRegistry::new();
        let provider = Arc::new(provider);
        let reviewer_reference = ReviewerModelKey::resolve(self.writer.configuration())
            .unwrap_or_else(|| reference.clone());
        let reviewer_provider = if reviewer_reference == reference {
            Arc::clone(&provider)
        } else {
            let (declaration, _model_id) = self
                .providers
                .resolve_model(&reviewer_reference)
                .map_err(|error| error.to_string())?;
            Arc::new(
                bootstrap::build_provider(
                    declaration.clone(),
                    self.credentials.clone(),
                    self.catalog.clone(),
                    self.login.clone(),
                )
                .map_err(|error| error.to_string())?,
            )
        };
        let reviewer = ModelReviewer::new(
            reviewer_provider,
            reviewer_reference.as_str(),
            ReviewerEffortKey::resolve(self.writer.configuration()).as_f64(),
        );
        let apply = match ApplyModelKey::resolve(self.writer.configuration()) {
            Some(reference) => {
                let (declaration, _model_id) = self
                    .providers
                    .resolve_model(&reference)
                    .map_err(|error| error.to_string())?;
                let apply_provider = bootstrap::build_provider(
                    declaration.clone(),
                    self.credentials.clone(),
                    self.catalog.clone(),
                    self.login.clone(),
                )
                .map_err(|error| error.to_string())?;
                (
                    Some(Arc::new(apply_provider) as Arc<dyn lh_core::Provider>),
                    Some(reference.as_str().to_owned()),
                )
            }
            None => (None, None),
        };
        Ok(lh_core::SessionCapabilities {
            provider,
            reviewer: Arc::new(reviewer),
            answerer: Arc::new(InteractiveAnswerer::new(self.engine_tx.clone())),
            asker: Arc::new(UnavailableAsker) as Arc<dyn QuestionAsker>,
            tools,
            extensions: Some(lh_core::ExtensionRequest {
                home: self.home.clone(),
                explicit_paths: self.explicit_extensions.clone(),
                trust: Arc::new(crate::engine::InteractiveTrustDecider {
                    engine_tx: self.engine_tx.clone(),
                }),
            }),
            current_dir: std::env::current_dir().ok(),
            events: Arc::new(ChannelEventSink::new(id.as_str(), self.engine_tx.clone())),
            model: model.to_owned(),
            thinking: self.thinking,
            configuration: self.shared_configuration.clone(),
            catalog: self.catalog_store.clone(),
            apply_provider: apply.0,
            apply_model: apply.1,
            provider_factory: Some(bootstrap::build_provider_factory(
                self.providers.clone(),
                self.credentials.clone(),
                self.catalog.clone(),
                self.login.clone(),
            )),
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

    let project = bootstrap::open_project_database(&workspace_root);
    let user = bootstrap::open_user_database(&home);
    let auth = bootstrap::open_auth_database(&home);
    let credentials = bootstrap::open_credential_store(auth);
    let catalog_store = bootstrap::open_catalog_store(&user);

    let extensions = bootstrap::load_extensions(
        &workspace_root,
        &home,
        &project,
        &explicit_extensions,
        &FailClosedTrust,
        Arc::new(AtomicBool::new(false)),
        now_ms(),
    )
    .await;
    let (providers, _errors) = bootstrap::build_provider_set(&extensions);
    let catalog = bootstrap::build_catalog_fetcher(&user, &extensions);
    let login = bootstrap::build_openai_login(credentials.clone());

    let ext_entries = bootstrap::extension_config_keys(&extensions);
    let extension_config_keys: Vec<String> = ext_entries
        .iter()
        .map(|entry| entry.name().to_owned())
        .collect();
    let mut frontend_keys = vec![
        KeyEntry::of::<KeymapOverridesKey>(),
        KeyEntry::of::<ThemeKey>(),
        KeyEntry::of::<NotificationsEnabledKey>(),
    ];
    frontend_keys.extend(ext_entries);
    let writer = bootstrap::open_configuration_writer(project.clone(), user.clone(), frontend_keys)
        .await
        .map_err(|error| error.to_string())?;
    let shared_configuration = SharedConfiguration::new(writer.configuration().clone());
    let configuration = writer.configuration();
    let loaded_extensions = summarize_extensions(&extensions, configuration);
    let acp_agents: Vec<crate::config::AcpAgentSummary> = loaded_extensions
        .iter()
        .filter_map(|ext| ext.acp_agent.clone())
        .collect();
    let default_model =
        ModelKey::resolve(configuration).map(|reference| reference.as_str().to_owned());
    let thinking = ThinkingKey::resolve(configuration).as_f64();
    let mode = ApprovalModeKey::resolve(configuration)
        .resolved_for_variant(cfg!(feature = "bundled"))
        .as_str()
        .to_owned();
    let auto_study_store = bootstrap::open_auto_study_store(project.clone());
    let auto_study = auto_study_store
        .read()
        .await
        .map_err(|error| error.to_string())?;
    let reviewer_model = ReviewerModelKey::resolve(configuration).map(|r| r.as_str().to_owned());
    let reviewer_model_configured = reviewer_model.is_some() || default_model.is_some();
    let edit_mode = EditModeKey::resolve(configuration).as_str().to_owned();
    let edit_apply_model = ApplyModelKey::resolve(configuration).map(|r| r.as_str().to_owned());
    let subagent_runner = configuration
        .resolved_text("subagents.backend")
        .unwrap_or("lh")
        .to_owned();
    let subagent_general_enabled = lh_core::SubagentsGeneralEnabledKey::resolve(configuration);
    let initial_ctx_window = match default_model.as_deref() {
        Some(reference) => lookup_cached_window(&catalog_store, reference).await,
        None => None,
    };
    let (theme, theme_diagnostic) = active_theme(&workspace_root, &ThemeKey::resolve(configuration));
    let keymap = Keymap::defaults().with_overrides(&KeymapOverridesKey::resolve(configuration));
    let notifications_enabled = NotificationsEnabledKey::resolve(configuration);

    let declarations: Vec<lh_core::ProviderDeclaration> =
        providers.declarations().cloned().collect();
    let providers_choices = resolve_provider_choices(&declarations, &credentials).await;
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

    let skills = bootstrap::discover_skills(&workspace_root, Some(&start), Some(&home));

    let state = AppState {
        tabs,
        sessions,
        overlay: None,
        pending_approvals: std::collections::VecDeque::new(),
        suspended_overlay: None,
        footer: crate::tasks::FooterState::new(),
        theme,
        keymap,
        notifications_enabled,
        terminal_focused: true,
        width: 80,
        height: 24,
        running: true,
        toast,
        brief_mode: false,
        copy_mode: false,
        alt_screen,
        tick: 0,
        last_notification_ms: None,
        last_empty_esc_ms: None,
        last_ctrl_c_ms: None,
        drag_selection: None,
        screen_selection: None,
        active_scrollbar_drag: None,
        reasoning_resent: provider_resends_reasoning(&providers, default_model.as_deref()),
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
        pending_onboarding: None,
        workspace_name,
        providers: providers_choices,
        current_provider,
        thinking,
        workspace_root: workspace_root.clone(),
        home: home.clone(),
        current_dir: start,
        skills,
        file_completion_request_id: 0,
    };

    let project_grants = bootstrap::open_project_grants(project.clone());
    let project_trust = bootstrap::open_trust_store(project.clone());
    let handles = Handles {
        workspace_root,
        home,
        explicit_extensions,
        project,
        user,
        writer,
        auto_study: auto_study_store,
        project_grants,
        project_trust,
        credentials,
        catalog,
        catalog_store,
        login,
        providers,
        bridges: HashMap::new(),
        engine_tx,
        default_model,
        thinking,
        shared_configuration,
        extension_config_keys,
        loaded_extensions,
        file_completion_job: None,
    };
    Ok((state, handles))
}

pub fn provider_resends_reasoning(providers: &ProviderSet, model: Option<&str>) -> bool {
    let Some(provider_id) = model.and_then(|m| m.split('/').next()) else {
        return false;
    };
    let Some(decl) = providers.get(provider_id) else {
        return false;
    };
    matches!(decl.format.as_str(), "responses" | "messages" | "gemini")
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
