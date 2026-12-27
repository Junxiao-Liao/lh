mod builders;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use crate::{
    bootstrap::session_open::open_runner_from_runtime,
    configuration::{ConfigurationError, ConfigurationWriter, KeyEntry, SharedConfiguration},
    extensions, mcp,
    provider::{
        CatalogFetcher, CatalogStore, CredentialStore, DecisionProvider, LoginRegistry,
        ModelProtocolStore, ProviderDeclaration, ProviderError, ProviderFactory, ProviderSet,
        http::HttpClient,
        login::{Endpoints, OpenAiLogin},
    },
    session::turn_loop::{SessionCapabilities, SessionRunner, TurnLoopError},
    store::{LazyDatabase, SessionId, TimestampMs},
    tools::{ToolPolicy, approval, stop_leftover_processes},
};

use self::builders::build_catalog_fetcher_with_http;
pub use self::builders::{
    LoadExtensionsRequest, build_decision_provider, build_provider_set, extension_config_keys,
    initialize_config_database, load_extensions, open_auth_database, open_catalog_store,
    open_configuration_writer, open_credential_store, open_extension_state_store,
    open_mcp_server_store, open_model_protocol_store, open_project_database, open_project_grants,
    open_project_install_store, open_stored_project_database, open_trust_store, open_user_database,
    open_user_install_store,
};

#[derive(Clone)]
pub struct ProjectDatabase {
    pub(super) database: LazyDatabase,
}

#[derive(Clone)]
pub struct UserDatabase {
    pub(super) database: LazyDatabase,
}

#[derive(Clone)]
pub struct AuthDatabase {
    pub(super) database: LazyDatabase,
}

pub struct WorkspaceRuntime {
    workspace_root: PathBuf,
    home: PathBuf,
    project: ProjectDatabase,
    user: UserDatabase,
    auth: AuthDatabase,
    http: HttpClient,
    credentials: CredentialStore,
    catalog_store: CatalogStore,
    protocol_store: ModelProtocolStore,
    project_grants: approval::ProjectGrantStore,
    trust_store: extensions::manifest::TrustStore,
    extension_state: extensions::ExtensionStateStore,
    mcp_servers: mcp::McpServerStore,
    mcp_manager: Arc<mcp::McpClientManager>,
    extensions: Arc<extensions::LoadedExtensions>,
    providers: ProviderSet,
    provider_errors: Vec<ProviderError>,
    catalog_fetcher: CatalogFetcher,
    openai_login: OpenAiLogin,
    login_registry: LoginRegistry,
    configuration: ConfigurationWriter,
    shared_configuration: SharedConfiguration,
    provider_factory: ProviderFactory,
}

pub struct WorkspaceRuntimeConfig<'a> {
    pub workspace_root: PathBuf,
    pub home: PathBuf,
    pub explicit_extensions: &'a [PathBuf],
    pub frontend_keys: Vec<KeyEntry>,
    pub trust: &'a dyn extensions::TrustDecider,
    pub interrupt: Arc<AtomicBool>,
    pub now: TimestampMs,
}

impl WorkspaceRuntime {
    pub async fn open(config: WorkspaceRuntimeConfig<'_>) -> Result<Self, ConfigurationError> {
        let WorkspaceRuntimeConfig {
            workspace_root,
            home,
            explicit_extensions,
            frontend_keys,
            trust,
            interrupt,
            now,
        } = config;
        let _ = tokio::task::spawn_blocking(stop_leftover_processes).await;
        let project = open_project_database(&workspace_root);
        let user = open_user_database(&home);
        let auth = open_auth_database(&home);
        let http = HttpClient::new();
        let credentials = open_credential_store(auth.clone());
        let catalog_store = open_catalog_store(&user);
        let protocol_store = open_model_protocol_store(&project, &user);
        let project_grants = open_project_grants(project.clone());
        let trust_store = open_trust_store(project.clone());
        let extension_state = open_extension_state_store(&project, &user);
        let mcp_servers = open_mcp_server_store(&project, &user);
        let mcp_manager = Arc::new(mcp::McpClientManager::new(
            workspace_root.clone(),
            home.clone(),
            mcp_servers.clone(),
            credentials.clone(),
            trust_store.clone(),
        ));
        let mut extensions = load_extensions(LoadExtensionsRequest {
            workspace_root: &workspace_root,
            home: &home,
            project: &project,
            user: &user,
            explicit: explicit_extensions,
            trust,
            interrupt,
            now,
        })
        .await;
        let (providers, provider_errors) = build_provider_set(&extensions);
        let catalog_fetcher = build_catalog_fetcher_with_http(&http, &user, &extensions);
        let openai_login =
            OpenAiLogin::new(Endpoints::default(), http.clone(), credentials.clone());
        let login_registry = LoginRegistry::with_openai(openai_login.clone());
        let mut all_keys = frontend_keys;
        all_keys.extend(extension_config_keys(&extensions));
        let configuration =
            open_configuration_writer(project.clone(), user.clone(), all_keys).await?;
        extensions::remove_tools_disabled_by_config(&mut extensions, configuration.configuration());
        let shared_configuration = SharedConfiguration::new(configuration.configuration().clone());
        let provider_factory = ProviderFactory::new(
            providers.clone(),
            credentials.clone(),
            catalog_fetcher.clone(),
            login_registry.clone(),
            http.clone(),
        )
        .with_protocol_sources(shared_configuration.clone(), protocol_store.clone());
        Ok(Self {
            workspace_root,
            home,
            project,
            user,
            auth,
            http,
            credentials,
            catalog_store,
            protocol_store,
            project_grants,
            trust_store,
            extension_state,
            mcp_servers,
            mcp_manager,
            extensions: Arc::new(extensions),
            providers,
            provider_errors,
            catalog_fetcher,
            openai_login,
            login_registry,
            configuration,
            shared_configuration,
            provider_factory,
        })
    }

    pub fn workspace_root(&self) -> &Path {
        &self.workspace_root
    }

    pub async fn fork_session(
        &self,
        source_id: &SessionId,
        now: TimestampMs,
    ) -> Result<SessionId, TurnLoopError> {
        super::session_open::fork_session(&self.workspace_root, source_id, now).await
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    pub fn project(&self) -> &ProjectDatabase {
        &self.project
    }

    pub fn user(&self) -> &UserDatabase {
        &self.user
    }

    pub fn auth(&self) -> &AuthDatabase {
        &self.auth
    }

    pub fn http(&self) -> &HttpClient {
        &self.http
    }

    pub fn credentials(&self) -> &CredentialStore {
        &self.credentials
    }

    pub fn catalog_store(&self) -> &CatalogStore {
        &self.catalog_store
    }

    pub fn protocol_store(&self) -> &ModelProtocolStore {
        &self.protocol_store
    }

    pub fn project_grants(&self) -> &approval::ProjectGrantStore {
        &self.project_grants
    }

    pub fn trust_store(&self) -> &extensions::manifest::TrustStore {
        &self.trust_store
    }

    pub fn extension_state(&self) -> &extensions::ExtensionStateStore {
        &self.extension_state
    }

    pub fn mcp_servers(&self) -> &mcp::McpServerStore {
        &self.mcp_servers
    }

    pub fn mcp_manager(&self) -> &Arc<mcp::McpClientManager> {
        &self.mcp_manager
    }

    pub fn extensions(&self) -> &Arc<extensions::LoadedExtensions> {
        &self.extensions
    }

    pub fn providers(&self) -> &ProviderSet {
        &self.providers
    }

    pub fn provider_errors(&self) -> &[ProviderError] {
        &self.provider_errors
    }

    pub fn catalog_fetcher(&self) -> &CatalogFetcher {
        &self.catalog_fetcher
    }

    pub fn openai_login(&self) -> &OpenAiLogin {
        &self.openai_login
    }

    pub fn login_registry(&self) -> &LoginRegistry {
        &self.login_registry
    }

    pub fn configuration(&self) -> &ConfigurationWriter {
        &self.configuration
    }

    pub fn configuration_mut(&mut self) -> &mut ConfigurationWriter {
        &mut self.configuration
    }

    pub fn sync_shared_configuration(&self) {
        self.shared_configuration
            .replace(self.configuration.configuration().clone());
    }

    pub fn shared_configuration(&self) -> SharedConfiguration {
        self.shared_configuration.clone()
    }

    pub fn provider_factory(&self) -> &ProviderFactory {
        &self.provider_factory
    }

    pub fn build_decision_provider(&self, declaration: ProviderDeclaration) -> DecisionProvider {
        DecisionProvider::new(declaration, self.credentials.clone(), self.http.clone())
    }

    pub async fn open_runner(
        &self,
        id: &SessionId,
        capabilities: SessionCapabilities,
        now: TimestampMs,
    ) -> Result<SessionRunner, TurnLoopError> {
        Box::pin(open_runner_from_runtime(
            self,
            id,
            capabilities,
            ToolPolicy::Normal,
            now,
        ))
        .await
    }

    pub async fn open_headless_runner(
        &self,
        id: &SessionId,
        capabilities: SessionCapabilities,
        allow_mutations: bool,
        now: TimestampMs,
    ) -> Result<SessionRunner, TurnLoopError> {
        Box::pin(open_runner_from_runtime(
            self,
            id,
            capabilities,
            ToolPolicy::Headless { allow_mutations },
            now,
        ))
        .await
    }

    pub async fn close_extensions(&self) {
        self.mcp_manager.close_all().await;
        self.project.database.checkpoint_if_open().await;
        self.user.database.checkpoint_if_open().await;
        self.auth.database.checkpoint_if_open().await;
    }

    pub async fn reload_extensions(
        &mut self,
        explicit_extensions: &[PathBuf],
        frontend_keys: Vec<KeyEntry>,
        trust: &dyn extensions::TrustDecider,
        interrupt: Arc<AtomicBool>,
        now: TimestampMs,
    ) -> Result<(), ConfigurationError> {
        *self = self
            .with_reloaded_extensions(explicit_extensions, frontend_keys, trust, interrupt, now)
            .await?;
        Ok(())
    }

    pub async fn with_reloaded_extensions(
        &self,
        explicit_extensions: &[PathBuf],
        frontend_keys: Vec<KeyEntry>,
        trust: &dyn extensions::TrustDecider,
        interrupt: Arc<AtomicBool>,
        now: TimestampMs,
    ) -> Result<Self, ConfigurationError> {
        self.close_extensions().await;
        let mut extensions = load_extensions(LoadExtensionsRequest {
            workspace_root: &self.workspace_root,
            home: &self.home,
            project: &self.project,
            user: &self.user,
            explicit: explicit_extensions,
            trust,
            interrupt,
            now,
        })
        .await;
        let (providers, provider_errors) = build_provider_set(&extensions);
        let catalog_fetcher = build_catalog_fetcher_with_http(&self.http, &self.user, &extensions);
        let mut all_keys = frontend_keys;
        all_keys.extend(extension_config_keys(&extensions));
        let configuration =
            open_configuration_writer(self.project.clone(), self.user.clone(), all_keys).await?;
        extensions::remove_tools_disabled_by_config(&mut extensions, configuration.configuration());
        self.shared_configuration
            .replace(configuration.configuration().clone());
        let provider_factory = ProviderFactory::new(
            providers.clone(),
            self.credentials.clone(),
            catalog_fetcher.clone(),
            self.login_registry.clone(),
            self.http.clone(),
        )
        .with_protocol_sources(
            self.shared_configuration.clone(),
            self.protocol_store.clone(),
        );
        Ok(Self {
            workspace_root: self.workspace_root.clone(),
            home: self.home.clone(),
            project: self.project.clone(),
            user: self.user.clone(),
            auth: self.auth.clone(),
            http: self.http.clone(),
            credentials: self.credentials.clone(),
            catalog_store: self.catalog_store.clone(),
            protocol_store: self.protocol_store.clone(),
            project_grants: self.project_grants.clone(),
            trust_store: self.trust_store.clone(),
            extension_state: self.extension_state.clone(),
            mcp_servers: self.mcp_servers.clone(),
            mcp_manager: Arc::clone(&self.mcp_manager),
            extensions: Arc::new(extensions),
            providers,
            provider_errors,
            catalog_fetcher,
            openai_login: self.openai_login.clone(),
            login_registry: self.login_registry.clone(),
            configuration,
            shared_configuration: self.shared_configuration.clone(),
            provider_factory,
        })
    }
}
