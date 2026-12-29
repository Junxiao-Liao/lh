pub(crate) mod ignored_settings;
mod initial_state;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

use lh_core::api::config::{ConfigurationWriter, KeyEntry, SharedConfiguration};
use lh_core::api::extensions::FailClosedTrust;
use lh_core::api::models::{
    CredentialStore, ModelKey, ModelProtocolStore, ModelReference, OpenAiLogin,
    ProviderDeclaration, ProviderSet, ThinkingKey,
};
use lh_core::api::session::{EventSink as _, SessionCapabilities, SessionEvent};
use lh_core::api::storage::SessionId;
use lh_core::api::tools::{ModelReviewer, ToolRegistry};
use lh_core::bootstrap;
use tokio::sync::mpsc;

pub use self::initial_state::summarize_extensions;
use self::initial_state::{InitialStateInputs, build_initial_state};
use crate::{
    app::{
        background::resolve_provider_choices,
        state::{AppState, EngineMessage, PendingSessionAction},
    },
    approval::InteractiveAnswerer,
    engine::{ChannelEventSink, SessionBridge, SideModels, now_ms},
    paths,
    question::InteractiveAsker,
    storage_cleanup::spawn_storage_cleanup,
    theme::ThemeKey,
};

pub struct PendingSessionOpen {
    pub workspace_root: PathBuf,
    pub project: bootstrap::ProjectDatabase,
    pub session_id: SessionId,
    pub capabilities: SessionCapabilities,
    pub reviewer_of_main_model: Option<Arc<ModelReviewer>>,
    pub engine_tx: mpsc::UnboundedSender<EngineMessage>,
}

pub struct LoadedRuntime {
    runtime: bootstrap::WorkspaceRuntime,
    provider_choices: Vec<crate::login::ProviderChoice>,
}

pub struct ReloadReport {
    pub extension_count: usize,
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
    pub open_sign_in: Option<tokio_util::sync::DropGuard>,
    pub storage_cleanup_started: bool,
    pub extension_reload_pending: bool,
    pub extension_reload_running: bool,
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
        self.extension_reload_pending |= self.extension_reload_running;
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

    pub fn find_session(&self, id: &str) -> Result<SessionId, String> {
        let session = SessionId::new(id).map_err(|error| error.to_string())?;
        if bootstrap::session_exists(self.workspace_root(), &session) {
            Ok(session)
        } else {
            Err(rust_i18n::t!("app.unknown_session", id = id).to_string())
        }
    }

    pub fn prepare_open_session(&self, id: &str) -> Result<PendingSessionOpen, String> {
        let session_id = SessionId::new(id).map_err(|error| error.to_string())?;
        let model = self
            .default_model
            .clone()
            .ok_or_else(|| rust_i18n::t!("app.no_model_configured").to_string())?;
        let (capabilities, reviewer_of_main_model) = self.capabilities(&session_id, &model)?;
        Ok(PendingSessionOpen {
            workspace_root: self.workspace_root().to_path_buf(),
            project: self.project().clone(),
            session_id,
            capabilities,
            reviewer_of_main_model,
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

    pub fn load_runtime_again(
        &self,
    ) -> impl Future<Output = Result<LoadedRuntime, String>> + Send + 'static {
        let workspace_root = self.workspace_root().to_path_buf();
        let home = self.home().to_path_buf();
        let explicit_extensions = self.explicit_extensions.clone();
        async move {
            let runtime = open_runtime(workspace_root, home, &explicit_extensions).await?;
            let declarations: Vec<ProviderDeclaration> =
                runtime.providers().declarations().cloned().collect();
            let provider_choices =
                resolve_provider_choices(&declarations, runtime.credentials()).await;
            Ok(LoadedRuntime {
                runtime,
                provider_choices,
            })
        }
    }

    pub fn use_runtime(&mut self, loaded: LoadedRuntime) -> ReloadReport {
        let LoadedRuntime {
            runtime,
            provider_choices,
        } = loaded;
        let extensions = runtime.extensions();
        let errors = extensions
            .errors
            .iter()
            .map(ToString::to_string)
            .chain(runtime.provider_errors().iter().map(ToString::to_string))
            .collect();
        let extension_count = extensions.extensions.len();
        self.extension_config_keys = extension_config_keys(&runtime);
        self.loaded_extensions = summarize_extensions(extensions, runtime.home());
        self.runtime = runtime;
        ReloadReport {
            extension_count,
            errors,
            provider_choices,
        }
    }

    fn capabilities(
        &self,
        id: &SessionId,
        model: &str,
    ) -> Result<(SessionCapabilities, Option<Arc<ModelReviewer>>), String> {
        let reference = ModelReference::parse(model)
            .ok_or_else(|| rust_i18n::t!("app.invalid_model", model = model).to_string())?;
        let factory = self.runtime.provider_factory();
        let resolved = factory
            .resolve(&reference)
            .map_err(|error| error.to_string())?;
        let provider = resolved.provider;
        let tools = ToolRegistry::new();
        let configuration = self.writer().configuration();
        let side_models = SideModels::choose(factory, configuration, &provider, reference.as_str());
        let events = ChannelEventSink::new(id.as_str(), self.engine_tx.clone());
        for message in side_models.problems {
            events.emit(SessionEvent::SystemNotice { message });
        }
        let (apply_provider, apply_model) = side_models.apply.unzip();
        let reviewer_of_main_model = side_models
            .reviewer_follows_main
            .then(|| Arc::clone(&side_models.reviewer));
        let capabilities = SessionCapabilities {
            provider,
            reviewer: side_models.reviewer,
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
            events: Arc::new(events),
            model: model.to_owned(),
            thinking: self.thinking,
            configuration: self.shared_configuration(),
            apply_provider,
            apply_model,
            provider_factory: Some(factory.clone()),
            native_delegation: lh_core::api::session::NativeDelegation::Enabled,
            long_commands: lh_core::api::tools::LongCommands::move_to_background(),
        };
        Ok((capabilities, reviewer_of_main_model))
    }
}

pub async fn initialize(
    engine_tx: mpsc::UnboundedSender<EngineMessage>,
    explicit_extensions: Vec<PathBuf>,
) -> Result<(AppState, Handles), String> {
    let start = std::env::current_dir().map_err(|error| error.to_string())?;
    let workspace_root = lh_core::api::project_state::resolve_workspace_root(&start)
        .map_err(|error| error.to_string())?;
    lh_core::api::project_state::ensure_state_tree(&workspace_root)
        .map_err(|error| error.to_string())?;
    let home = paths::home();
    let official_sync = crate::ext::ensure_auto_installed(&home).ok();

    let runtime = open_runtime(workspace_root.clone(), home.clone(), &explicit_extensions).await?;
    let extension_config_keys = extension_config_keys(&runtime);
    let configuration = runtime.configuration().configuration();
    let loaded_extensions = summarize_extensions(runtime.extensions(), &home);
    let default_model =
        ModelKey::resolve(configuration).map(|reference| reference.as_str().to_owned());
    let thinking = ThinkingKey::resolve(configuration).as_f64();
    let declarations: Vec<ProviderDeclaration> =
        runtime.providers().declarations().cloned().collect();
    let providers_choices = resolve_provider_choices(&declarations, runtime.credentials()).await;
    let state = build_initial_state(
        configuration,
        &workspace_root,
        &home,
        &start,
        &engine_tx,
        InitialStateInputs {
            default_model: default_model.as_deref(),
            thinking,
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
        open_sign_in: None,
        storage_cleanup_started: false,
        extension_reload_pending: false,
        extension_reload_running: false,
        actions_after_open: HashMap::new(),
    };
    Ok((state, handles))
}

async fn open_runtime(
    workspace_root: PathBuf,
    home: PathBuf,
    explicit_extensions: &[PathBuf],
) -> Result<bootstrap::WorkspaceRuntime, String> {
    bootstrap::WorkspaceRuntime::open(bootstrap::WorkspaceRuntimeConfig {
        workspace_root,
        home,
        explicit_extensions,
        frontend_keys: frontend_config_keys(),
        trust: &FailClosedTrust,
        interrupt: Arc::new(AtomicBool::new(false)),
        now: now_ms(),
    })
    .await
    .map_err(|error| error.to_string())
}

fn extension_config_keys(runtime: &bootstrap::WorkspaceRuntime) -> Vec<String> {
    bootstrap::extension_config_keys(runtime.extensions())
        .iter()
        .map(|entry| entry.name().to_owned())
        .collect()
}

pub(crate) fn frontend_config_keys() -> Vec<KeyEntry> {
    vec![KeyEntry::of::<ThemeKey>()]
}
