use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use crate::{
    bootstrap::registry::{
        auth_models, configuration_families, configuration_keys, project_models, user_models,
    },
    configuration::{ConfigurationError, ConfigurationWriter, KeyEntry},
    extensions, mcp,
    project_state::{project_config_database, user_auth_database, user_config_database},
    provider::{
        self, CatalogFetcher, CatalogStore, CredentialStore, DecisionProvider, DeclaredProvider,
        LoginRegistry, ModelProtocolStore, ProviderError, ProviderFactory, ProviderSet,
        ReaderRegistry,
        http::HttpClient,
        login::{Endpoints, OpenAiLogin},
    },
    store::{LazyDatabase, StoredProject, TimestampMs},
    tools::approval,
};

use super::{AuthDatabase, ProjectDatabase, UserDatabase};

pub fn open_project_database(workspace_root: &Path) -> ProjectDatabase {
    open_project_database_at(project_config_database(workspace_root))
}

pub fn open_stored_project_database(project: &StoredProject) -> ProjectDatabase {
    open_project_database_at(project.config_database.clone())
}

fn open_project_database_at(path: PathBuf) -> ProjectDatabase {
    ProjectDatabase {
        database: LazyDatabase::with_kind(
            path,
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

pub async fn initialize_config_database(
    path: &Path,
    scope: crate::configuration::WriteScope,
) -> Result<(), crate::store::DatabaseError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| {
            crate::store::DatabaseError::CreateDirectory {
                path: parent.to_path_buf(),
                source,
            }
        })?;
    }
    let (models, kind) = match scope {
        crate::configuration::WriteScope::Project => {
            (project_models(), crate::store::DbSchemaKind::Project)
        }
        crate::configuration::WriteScope::Global => {
            (user_models(), crate::store::DbSchemaKind::User)
        }
    };
    let mut db = crate::store::connect(path, models).await?;
    crate::store::ensure_schema_version(&mut db, path, "initialize", kind).await?;
    crate::store::checkpoint_wal_truncate(&mut db).await;
    Ok(())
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

pub(super) fn build_catalog_fetcher_with_http(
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

pub async fn load_extensions(request: LoadExtensionsRequest<'_>) -> extensions::LoadedExtensions {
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
