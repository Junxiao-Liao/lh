use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use crate::{
    configuration::{self, ConfigurationError, ConfigurationWriter, KeyEntry},
    entry_tree, extensions, input_admission,
    project_state::{
        project_config_database, sessions_directory, user_auth_database, user_config_database,
    },
    provider::{
        self, CatalogFetcher, CatalogStore, CredentialStore, DecisionProvider, DeclaredProvider,
        ProviderError, ProviderSet, ReaderRegistry,
        http::HttpClient,
        login::{Endpoints, OpenAiLogin},
    },
    session::{self, SessionError, SessionOwnership, initialize, turn_loop},
    session_plan,
    store::{LazyDatabase, SessionDatabase, SessionId, TimestampMs, connect},
    tools::{approval, results},
};

/// The project database opened once: configuration and project grants share
/// this one connection. The token is opaque — only bootstrap functions accept
/// it, so no caller holds a raw connection.
#[derive(Clone)]
pub struct ProjectDatabase {
    database: LazyDatabase,
}

/// The user-scoped configuration database under `home/.local/share/lh/`.
#[derive(Clone)]
pub struct UserDatabase {
    database: LazyDatabase,
}

/// The user credential database under `home/.local/share/lh/auth.db`, protected
/// by owner-only permissions.
#[derive(Clone)]
pub struct AuthDatabase {
    database: LazyDatabase,
}

pub async fn open_session(
    sessions_directory: &Path,
    id: &SessionId,
    now: TimestampMs,
) -> Result<SessionDatabase, SessionError> {
    let path = sessions_directory.join(format!("{}.db", id.as_str()));
    let mut db = connect(&path, session_models())
        .await
        .map_err(SessionError::Database)?;
    initialize(&mut db, &path, id, now).await?;
    Ok(SessionDatabase::new(db, path, id.clone()))
}

pub fn open_project_database(workspace_root: &Path) -> ProjectDatabase {
    let mut models = toasty::ModelSet::new();
    configuration::register(&mut models);
    approval::register_project(&mut models);
    extensions::register_project(&mut models);
    ProjectDatabase {
        database: LazyDatabase::new(project_config_database(workspace_root), models),
    }
}

pub fn open_user_database(home: &Path) -> UserDatabase {
    let mut models = toasty::ModelSet::new();
    configuration::register(&mut models);
    provider::catalog::register(&mut models);
    UserDatabase {
        database: LazyDatabase::new(user_config_database(home), models),
    }
}

pub fn open_auth_database(home: &Path) -> AuthDatabase {
    let mut models = toasty::ModelSet::new();
    provider::credentials::register(&mut models);
    AuthDatabase {
        database: LazyDatabase::new(user_auth_database(home), models),
    }
}

/// The typed credential store over the user credential database.
pub fn open_credential_store(auth: AuthDatabase) -> CredentialStore {
    CredentialStore::new(auth.database)
}

/// The typed catalog store over the shared user configuration connection.
pub fn open_catalog_store(user: &UserDatabase) -> CatalogStore {
    CatalogStore::new(user.database.clone())
}

/// Assembles the catalog fetcher, registering each loaded extension's catalog
/// readers into the open registry beside the core shape reader.
pub fn build_catalog_fetcher(
    user: &UserDatabase,
    extensions: &extensions::LoadedExtensions,
) -> CatalogFetcher {
    let mut readers = ReaderRegistry::new();
    for extension in &extensions.extensions {
        for reader in &extension.readers {
            readers.register(
                reader.name.clone(),
                Arc::new(extensions::capability::ExtensionCatalogReader::new(
                    Arc::clone(&extension.runtime),
                    reader.name.clone(),
                )),
            );
        }
    }
    CatalogFetcher::new(HttpClient::new(), open_catalog_store(user), readers)
}

/// Collects the user provider declarations from loaded extensions and merges
/// them with the bundled declaration by id.
pub fn build_provider_set(
    extensions: &extensions::LoadedExtensions,
) -> (ProviderSet, Vec<ProviderError>) {
    let declarations = extensions
        .extensions
        .iter()
        .filter_map(|extension| extension.provider.clone())
        .collect();
    ProviderSet::new(declarations)
}

/// Builds a turn provider for one declaration.
pub fn build_provider(
    declaration: provider::ProviderDeclaration,
    credentials: CredentialStore,
    catalog: CatalogFetcher,
    login: OpenAiLogin,
) -> Result<DeclaredProvider, ProviderError> {
    DeclaredProvider::new(declaration, credentials, catalog, HttpClient::new(), login)
}

/// Builds a decision provider for one declaration.
pub fn build_decision_provider(
    declaration: provider::ProviderDeclaration,
    credentials: CredentialStore,
) -> DecisionProvider {
    DecisionProvider::new(declaration, credentials, HttpClient::new())
}

/// Builds the OpenAI subscription login flow over the credential store.
pub fn build_openai_login(credentials: CredentialStore) -> OpenAiLogin {
    OpenAiLogin::new(Endpoints::default(), HttpClient::new(), credentials)
}

/// The configuration write capability. It is the only public constructor of a
/// write-capable configuration handle. The frontend supplies its own keys; the
/// composition root assembles them with the engine's. Scope choice is frontend
/// policy: every write through the returned writer takes an explicit scope.
pub async fn open_configuration_writer(
    project: ProjectDatabase,
    user: UserDatabase,
    frontend_keys: Vec<KeyEntry>,
) -> Result<ConfigurationWriter, ConfigurationError> {
    let mut keys = configuration_keys();
    keys.extend(frontend_keys);
    ConfigurationWriter::open(project.database, user.database, keys).await
}

/// The typed project-grant store over the shared project connection.
pub fn open_project_grants(project: ProjectDatabase) -> approval::ProjectGrantStore {
    approval::ProjectGrantStore::new(project.database)
}

/// Lists the workspace's sessions for the picker, newest first, without
/// loading full histories or creating files.
pub async fn list_sessions(workspace_root: &Path) -> Vec<session::SessionListing> {
    session::list_sessions(&sessions_directory(workspace_root)).await
}

/// Loads extensions over the shared project connection without opening a
/// session. The composition root and the authoring checks use this entry.
pub async fn load_extensions(
    workspace_root: &Path,
    home: &Path,
    project: &ProjectDatabase,
    explicit: &[PathBuf],
    trust: &dyn extensions::TrustDecider,
    interrupt: Arc<AtomicBool>,
    now: TimestampMs,
) -> extensions::LoadedExtensions {
    extensions::load(
        workspace_root,
        home,
        explicit,
        project.database.clone(),
        trust,
        interrupt,
        now,
    )
    .await
}

pub async fn open_runner(
    workspace_root: &Path,
    project: ProjectDatabase,
    id: &SessionId,
    mut capabilities: turn_loop::SessionCapabilities,
    now: TimestampMs,
) -> Result<turn_loop::SessionRunner, turn_loop::TurnLoopError> {
    let sessions_directory = sessions_directory(workspace_root);
    let database_path = sessions_directory.join(format!("{}.db", id.as_str()));
    let ownership = SessionOwnership::acquire(database_path)
        .map_err(|lock_file| turn_loop::TurnLoopError::Busy { lock_file })?;
    let database = open_session(&sessions_directory, id, now)
        .await
        .map_err(turn_loop::TurnLoopError::Session)?;
    let interrupt = Arc::new(AtomicBool::new(false));
    let extensions = match &capabilities.extensions {
        Some(request) => {
            extensions::load(
                workspace_root,
                &request.home,
                &request.explicit_paths,
                project.database.clone(),
                request.trust.as_ref(),
                Arc::clone(&interrupt),
                now,
            )
            .await
        }
        None => extensions::LoadedExtensions {
            extensions: Vec::new(),
            errors: Vec::new(),
        },
    };
    for extension in &extensions.extensions {
        for tool in &extension.tools {
            capabilities
                .tools
                .register(Arc::new(extensions::capability::ExtensionTool::new(
                    Arc::clone(&extension.runtime),
                    tool.clone(),
                    extension.declared.clone(),
                    workspace_root.to_path_buf(),
                    id.as_str().to_owned(),
                )));
        }
    }
    let engine = turn_loop::SessionEngine::assemble(
        workspace_root.to_path_buf(),
        database,
        ownership,
        capabilities,
        approval::ProjectGrantStore::new(project.database),
        extensions,
        interrupt,
    );
    Ok(turn_loop::SessionRunner::new(engine))
}

fn configuration_keys() -> Vec<KeyEntry> {
    let mut keys = configuration::config_keys();
    keys.extend(approval::config_keys());
    keys.extend(provider::keys::config_keys());
    keys
}

fn session_models() -> toasty::ModelSet {
    let mut set = toasty::ModelSet::new();
    session::register(&mut set);
    entry_tree::register(&mut set);
    input_admission::register(&mut set);
    session_plan::register(&mut set);
    turn_loop::register(&mut set);
    results::register(&mut set);
    approval::register_session(&mut set);
    approval::register_decisions(&mut set);
    set
}
