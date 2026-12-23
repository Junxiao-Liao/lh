use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use crate::{
    configuration::{ConfigurationError, ConfigurationWriter, KeyEntry, SharedConfiguration},
    extensions, mcp,
    project_state::{project_config_database, user_auth_database, user_config_database},
    provider::{
        self, CatalogFetcher, CatalogStore, CredentialStore, DecisionProvider, DeclaredProvider,
        LoginRegistry, ModelProtocolStore, ProviderDeclaration, ProviderError, ProviderFactory,
        ProviderSet, ReaderRegistry,
        http::HttpClient,
        login::{Endpoints, OpenAiLogin},
    },
    session::turn_loop::{SessionCapabilities, SessionRunner, TurnLoopError},
    store::{LazyDatabase, SessionId, TimestampMs},
    tools::{ToolPolicy, approval},
};

use super::{
    extension_ops::ExtensionInstaller,
    registry::{
        auth_models, configuration_families, configuration_keys, project_models, user_models,
    },
    session_open::open_runner_from_runtime,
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
        let extensions = Arc::new(
            load_extensions(LoadExtensionsRequest {
                workspace_root: &workspace_root,
                home: &home,
                project: &project,
                user: &user,
                explicit: explicit_extensions,
                trust,
                interrupt,
                now,
            })
            .await,
        );
        let (providers, provider_errors) = build_provider_set(&extensions);
        let catalog_fetcher = build_catalog_fetcher_with_http(&http, &user, &extensions);
        let openai_login =
            OpenAiLogin::new(Endpoints::default(), http.clone(), credentials.clone());
        let login_registry = LoginRegistry::with_openai(openai_login.clone());
        let mut all_keys = frontend_keys;
        all_keys.extend(extension_config_keys(&extensions));
        let configuration =
            open_configuration_writer(project.clone(), user.clone(), all_keys).await?;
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
            extensions,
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

    pub fn extension_installer(&self) -> ExtensionInstaller {
        ExtensionInstaller::new(
            self.workspace_root.clone(),
            self.home.clone(),
            self.user.clone(),
            self.project.clone(),
        )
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
        open_runner_from_runtime(self, id, capabilities, ToolPolicy::Normal, now).await
    }

    pub async fn open_headless_runner(
        &self,
        id: &SessionId,
        capabilities: SessionCapabilities,
        allow_mutations: bool,
        now: TimestampMs,
    ) -> Result<SessionRunner, TurnLoopError> {
        open_runner_from_runtime(
            self,
            id,
            capabilities,
            ToolPolicy::Headless { allow_mutations },
            now,
        )
        .await
    }

    pub async fn close_extensions(&self) {
        self.mcp_manager.close_all().await;
        for extension in &self.extensions.extensions {
            if let Some(scripted) = &extension.scripted {
                scripted.runtime.close().await;
            }
        }
    }

    pub async fn reload_extensions(
        &mut self,
        explicit_extensions: &[PathBuf],
        frontend_keys: Vec<KeyEntry>,
        trust: &dyn extensions::TrustDecider,
        interrupt: Arc<AtomicBool>,
        now: TimestampMs,
    ) -> Result<(), ConfigurationError> {
        self.close_extensions().await;
        let extensions = Arc::new(
            load_extensions(LoadExtensionsRequest {
                workspace_root: &self.workspace_root,
                home: &self.home,
                project: &self.project,
                user: &self.user,
                explicit: explicit_extensions,
                trust,
                interrupt,
                now,
            })
            .await,
        );
        let (providers, provider_errors) = build_provider_set(&extensions);
        let catalog_fetcher = build_catalog_fetcher_with_http(&self.http, &self.user, &extensions);
        let mut all_keys = frontend_keys;
        all_keys.extend(extension_config_keys(&extensions));
        let configuration =
            open_configuration_writer(self.project.clone(), self.user.clone(), all_keys).await?;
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
        self.extensions = extensions;
        self.providers = providers;
        self.provider_errors = provider_errors;
        self.catalog_fetcher = catalog_fetcher;
        self.configuration = configuration;
        self.provider_factory = provider_factory;
        Ok(())
    }
}

pub fn open_project_database(workspace_root: &Path) -> ProjectDatabase {
    ProjectDatabase {
        database: LazyDatabase::with_kind(
            project_config_database(workspace_root),
            crate::store::lease::DbKind::Project,
            crate::store::DbSchemaKind::Project,
            project_models(),
        ),
    }
}

pub fn open_user_database(home: &Path) -> UserDatabase {
    UserDatabase {
        database: LazyDatabase::new(
            user_config_database(home),
            crate::store::DbSchemaKind::User,
            user_models(),
        ),
    }
}

pub fn open_auth_database(home: &Path) -> AuthDatabase {
    AuthDatabase {
        database: LazyDatabase::new(
            user_auth_database(home),
            crate::store::DbSchemaKind::Auth,
            auth_models(),
        ),
    }
}

pub fn open_credential_store(auth: AuthDatabase) -> CredentialStore {
    CredentialStore::new(auth.database)
}

pub fn open_catalog_store(user: &UserDatabase) -> CatalogStore {
    CatalogStore::new(user.database.clone())
}

pub fn open_model_protocol_store(
    project: &ProjectDatabase,
    user: &UserDatabase,
) -> ModelProtocolStore {
    ModelProtocolStore::new(project.database.clone(), user.database.clone())
}

pub fn build_catalog_fetcher(
    user: &UserDatabase,
    extensions: &extensions::LoadedExtensions,
) -> CatalogFetcher {
    build_catalog_fetcher_with_http(&HttpClient::new(), user, extensions)
}

fn build_catalog_fetcher_with_http(
    http: &HttpClient,
    user: &UserDatabase,
    extensions: &extensions::LoadedExtensions,
) -> CatalogFetcher {
    let mut readers = ReaderRegistry::new();
    for extension in &extensions.extensions {
        if !extension.enabled {
            continue;
        }
        if let Some(scripted) = &extension.scripted {
            for reader in &scripted.readers {
                readers.register(
                    reader.name.clone(),
                    Arc::new(extensions::capability::ExtensionCatalogReader::new(
                        Arc::clone(&scripted.runtime),
                        reader.name.clone(),
                    )),
                );
            }
        }
    }
    CatalogFetcher::new(http.clone(), open_catalog_store(user), readers)
}

pub fn build_provider_set(
    extensions: &extensions::LoadedExtensions,
) -> (ProviderSet, Vec<ProviderError>) {
    let declarations = extensions
        .extensions
        .iter()
        .filter(|extension| extension.enabled)
        .filter_map(|extension| extension.provider.clone())
        .collect();
    ProviderSet::new(declarations)
}

pub fn build_provider(
    declaration: provider::ProviderDeclaration,
    credentials: CredentialStore,
    catalog: CatalogFetcher,
    login: OpenAiLogin,
) -> Result<DeclaredProvider, ProviderError> {
    DeclaredProvider::new(
        declaration,
        credentials,
        catalog,
        HttpClient::new(),
        LoginRegistry::with_openai(login),
    )
}

pub fn build_provider_with_flows(
    declaration: provider::ProviderDeclaration,
    credentials: CredentialStore,
    catalog: CatalogFetcher,
    login_flows: LoginRegistry,
) -> Result<DeclaredProvider, ProviderError> {
    DeclaredProvider::new(
        declaration,
        credentials,
        catalog,
        HttpClient::new(),
        login_flows,
    )
}

pub fn build_provider_factory(
    providers: ProviderSet,
    credentials: CredentialStore,
    catalog: CatalogFetcher,
    login: OpenAiLogin,
) -> ProviderFactory {
    ProviderFactory::new(
        providers,
        credentials,
        catalog,
        LoginRegistry::with_openai(login),
        HttpClient::new(),
    )
}

pub fn build_provider_factory_with_flows(
    providers: ProviderSet,
    credentials: CredentialStore,
    catalog: CatalogFetcher,
    login_flows: LoginRegistry,
) -> ProviderFactory {
    ProviderFactory::new(
        providers,
        credentials,
        catalog,
        login_flows,
        HttpClient::new(),
    )
}

pub fn extension_config_keys(extensions: &extensions::LoadedExtensions) -> Vec<KeyEntry> {
    extensions::config_keys(extensions)
}

pub fn build_decision_provider(
    declaration: provider::ProviderDeclaration,
    credentials: CredentialStore,
) -> DecisionProvider {
    DecisionProvider::new(declaration, credentials, HttpClient::new())
}

pub fn build_openai_login(credentials: CredentialStore) -> OpenAiLogin {
    OpenAiLogin::new(Endpoints::default(), HttpClient::new(), credentials)
}

pub fn build_login_registry(credentials: CredentialStore) -> LoginRegistry {
    LoginRegistry::with_openai(build_openai_login(credentials))
}

pub async fn open_configuration_writer(
    project: ProjectDatabase,
    user: UserDatabase,
    frontend_keys: Vec<KeyEntry>,
) -> Result<ConfigurationWriter, ConfigurationError> {
    let mut keys = configuration_keys();
    keys.extend(frontend_keys);
    ConfigurationWriter::open(
        project.database,
        user.database,
        keys,
        configuration_families(),
    )
    .await
}

pub fn open_project_grants(project: ProjectDatabase) -> approval::ProjectGrantStore {
    approval::ProjectGrantStore::new(project.database)
}

pub fn open_trust_store(project: ProjectDatabase) -> extensions::manifest::TrustStore {
    extensions::manifest::TrustStore::new(project.database)
}

pub fn open_extension_state_store(
    project: &ProjectDatabase,
    user: &UserDatabase,
) -> extensions::ExtensionStateStore {
    extensions::ExtensionStateStore::new(project.database.clone(), user.database.clone())
}

pub fn open_mcp_server_store(
    project: &ProjectDatabase,
    user: &UserDatabase,
) -> mcp::McpServerStore {
    mcp::McpServerStore::new(project.database.clone(), user.database.clone())
}

pub fn open_user_install_store(user: &UserDatabase) -> extensions::InstallStore {
    extensions::InstallStore::new(user.database.clone(), extensions::InstallScope::User)
}

pub fn open_project_install_store(project: &ProjectDatabase) -> extensions::InstallStore {
    extensions::InstallStore::new(project.database.clone(), extensions::InstallScope::Project)
}

pub struct LoadExtensionsRequest<'a> {
    pub workspace_root: &'a Path,
    pub home: &'a Path,
    pub project: &'a ProjectDatabase,
    pub user: &'a UserDatabase,
    pub explicit: &'a [PathBuf],
    pub trust: &'a dyn extensions::TrustDecider,
    pub interrupt: Arc<AtomicBool>,
    pub now: TimestampMs,
}

pub async fn load_extensions(
    request: LoadExtensionsRequest<'_>,
) -> extensions::LoadedExtensions {
    extensions::load(extensions::LoadRequest {
        workspace_root: request.workspace_root,
        home: request.home,
        explicit: request.explicit,
        project_database: request.project.database.clone(),
        user_database: request.user.database.clone(),
        trust: request.trust,
        interrupt: request.interrupt,
        now: request.now,
    })
    .await
}
