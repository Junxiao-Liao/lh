mod initial_state;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

use lh_core::api::config::{ConfigurationWriter, KeyEntry, SharedConfiguration};
use lh_core::api::extensions::FailClosedTrust;
use lh_core::api::models::{
    CredentialStore, ModelKey, ModelProtocolStore, ModelReference, OpenAiLogin, ProviderSet,
    ThinkingKey,
};
use lh_core::api::storage::SessionId;
use lh_core::api::tools::{
    ApplyModelKey, ModelReviewer, ReviewerEffortKey, ReviewerModelKey, ToolRegistry,
};
use lh_core::bootstrap;
use tokio::sync::mpsc;

use self::initial_state::{InitialStateInputs, build_initial_state};
pub use self::initial_state::{lookup_cached_window, summarize_extensions};
use crate::{
    app::{
        background::resolve_provider_choices,
        state::{AppState, EngineMessage, PendingSessionAction},
    },
    approval::InteractiveAnswerer,
    engine::{ChannelEventSink, SessionBridge, now_ms},
    paths,
    question::InteractiveAsker,
    storage_cleanup::spawn_storage_cleanup,
    theme::ThemeKey,
};

pub struct PendingSessionOpen {
    pub workspace_root: PathBuf,
    pub project: bootstrap::ProjectDatabase,
    pub session_id: SessionId,
    pub capabilities: lh_core::api::session::SessionCapabilities,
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
    pub bridges: HashMap<String, SessionBridge>,
    pub engine_tx: mpsc::UnboundedSender<EngineMessage>,
    pub default_model: Option<String>,
    pub thinking: f64,
    pub extension_config_keys: Vec<String>,
    pub loaded_extensions: Vec<crate::config::ExtensionSummary>,
    pub file_completion_job: Option<tokio_util::sync::CancellationToken>,
    pub storage_cleanup_started: bool,
    pub extension_reload_pending: bool,
    pub actions_after_open: HashMap<String, Vec<PendingSessionAction>>,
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

    pub fn project_grants(&self) -> &lh_core::api::tools::ProjectGrantStore {
        self.runtime.project_grants()
    }

    pub fn project_trust(&self) -> &lh_core::api::extensions::TrustStore {
        self.runtime.trust_store()
    }

    pub fn model_protocols(&self) -> &ModelProtocolStore {
        self.runtime.protocol_store()
    }

    pub fn credentials(&self) -> &CredentialStore {
        self.runtime.credentials()
    }

    pub fn catalog(&self) -> &lh_core::api::models::CatalogFetcher {
        self.runtime.catalog_fetcher()
    }

    pub fn catalog_store(&self) -> &lh_core::api::models::CatalogStore {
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
            .ok_or_else(|| rust_i18n::t!("app.no_model_configured").to_string())?;
        let capabilities = self.capabilities(&session_id, &model)?;
        Ok(PendingSessionOpen {
            workspace_root: self.workspace_root().to_path_buf(),
            project: self.project().clone(),
            session_id,
            capabilities,
            engine_tx: self.engine_tx.clone(),
        })
    }

    pub fn start_storage_cleanup(&mut self) {
        if !std::mem::replace(&mut self.storage_cleanup_started, true) {
            spawn_storage_cleanup(
                self.workspace_root(),
                self.home(),
                self.writer().configuration(),
            );
        }
    }

    pub async fn open_session(&mut self, id: &str) -> Result<(), String> {
        if self.bridges.contains_key(id) {
            return Ok(());
        }
        let pending = self.prepare_open_session(id)?;
        let bridge = Box::pin(SessionBridge::open(
            &pending.workspace_root,
            pending.project,
            &pending.session_id,
            pending.capabilities,
            pending.engine_tx,
        ))
        .await?;
        self.bridges.insert(id.to_owned(), bridge);
        Ok(())
    }

    pub async fn refresh_saved_activation(&mut self, name: &str) {
        let Ok(Some(saved)) = self.runtime.extension_state().resolve(name).await else {
            return;
        };
        for extension in self
            .loaded_extensions
            .iter_mut()
            .filter(|extension| extension.name == name)
        {
            extension.enabled = saved.enabled;
            extension.enabled_scope = Some(saved.scope);
        }
    }

    pub async fn reload_extensions(&mut self) -> Result<ReloadReport, String> {
        self.extension_reload_pending = false;
        let runtime = bootstrap::WorkspaceRuntime::open(bootstrap::WorkspaceRuntimeConfig {
            workspace_root: self.workspace_root().to_path_buf(),
            home: self.home().to_path_buf(),
            explicit_extensions: &self.explicit_extensions,
            frontend_keys: frontend_config_keys(),
            trust: &FailClosedTrust,
            interrupt: Arc::new(AtomicBool::new(false)),
            now: now_ms(),
        })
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

        let extension_config_keys: Vec<String> =
            bootstrap::extension_config_keys(runtime.extensions())
                .iter()
                .map(|entry| entry.name().to_owned())
                .collect();
        let loaded_extensions = summarize_extensions(runtime.extensions());

        self.runtime = runtime;
        self.extension_config_keys = extension_config_keys;
        self.loaded_extensions = loaded_extensions;

        for (_, bridge) in self.bridges.drain() {
            Box::pin(bridge.close()).await;
        }

        let declarations: Vec<lh_core::api::models::ProviderDeclaration> =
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
    ) -> Result<lh_core::api::session::SessionCapabilities, String> {
        let reference = ModelReference::parse(model)
            .ok_or_else(|| rust_i18n::t!("app.invalid_model", model = model).to_string())?;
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
        Ok(lh_core::api::session::SessionCapabilities {
            provider,
            reviewer: Arc::new(reviewer),
            answerer: Arc::new(InteractiveAnswerer::new(self.engine_tx.clone())),
            asker: Arc::new(InteractiveAsker::new(self.engine_tx.clone())),
            tools,
            extensions: Some(lh_core::api::session::ExtensionRequest {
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
            native_delegation: lh_core::api::session::NativeDelegation::Enabled,
        })
    }
}

pub async fn initialize(
    engine_tx: mpsc::UnboundedSender<EngineMessage>,
    explicit_extensions: Vec<PathBuf>,
    alt_screen: bool,
) -> Result<(AppState, Handles), String> {
    let start = std::env::current_dir().map_err(|error| error.to_string())?;
    let workspace_root = lh_core::api::project_state::resolve_workspace_root(&start)
        .map_err(|error| error.to_string())?;
    lh_core::api::project_state::ensure_state_tree(&workspace_root)
        .map_err(|error| error.to_string())?;
    let home = paths::home();
    let official_sync = crate::ext::ensure_auto_installed(&home).ok();

    let runtime = bootstrap::WorkspaceRuntime::open(bootstrap::WorkspaceRuntimeConfig {
        workspace_root: workspace_root.clone(),
        home: home.clone(),
        explicit_extensions: &explicit_extensions,
        frontend_keys: frontend_config_keys(),
        trust: &FailClosedTrust,
        interrupt: Arc::new(AtomicBool::new(false)),
        now: now_ms(),
    })
    .await
    .map_err(|error| error.to_string())?;

    let extension_config_keys: Vec<String> = bootstrap::extension_config_keys(runtime.extensions())
        .iter()
        .map(|entry| entry.name().to_owned())
        .collect();
    let configuration = runtime.configuration().configuration();
    let loaded_extensions = summarize_extensions(runtime.extensions());
    let default_model =
        ModelKey::resolve(configuration).map(|reference| reference.as_str().to_owned());
    let thinking = ThinkingKey::resolve(configuration).as_f64();
    let declarations: Vec<lh_core::api::models::ProviderDeclaration> =
        runtime.providers().declarations().cloned().collect();
    let (initial_ctx_window, providers_choices) = tokio::join!(
        async {
            match default_model.as_deref() {
                Some(reference) => lookup_cached_window(runtime.catalog_store(), reference).await,
                None => None,
            }
        },
        resolve_provider_choices(&declarations, runtime.credentials()),
    );
    let state = build_initial_state(
        configuration,
        &workspace_root,
        &home,
        &start,
        &engine_tx,
        InitialStateInputs {
            default_model: default_model.as_deref(),
            thinking,
            alt_screen,
            initial_ctx_window,
            providers_choices,
            loaded_extensions: loaded_extensions.clone(),
            official_sync,
        },
    );

    let handles = Handles {
        runtime,
        current_dir: start,
        explicit_extensions,
        bridges: HashMap::new(),
        engine_tx,
        default_model,
        thinking,
        extension_config_keys,
        loaded_extensions,
        file_completion_job: None,
        storage_cleanup_started: false,
        extension_reload_pending: false,
        actions_after_open: HashMap::new(),
    };
    Ok((state, handles))
}

pub(crate) fn frontend_config_keys() -> Vec<KeyEntry> {
    vec![KeyEntry::of::<ThemeKey>()]
}
