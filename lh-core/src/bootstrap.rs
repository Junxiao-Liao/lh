use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use crate::{
    agents,
    configuration::{self, ConfigurationError, ConfigurationWriter, KeyEntry},
    entry_tree, extensions, input_admission,
    project_state::{
        project_config_database, sessions_directory, user_auth_database, user_config_database,
    },
    provider::{
        self, CatalogFetcher, CatalogStore, CredentialStore, DecisionProvider, DeclaredProvider,
        LoginRegistry, ProviderError, ProviderSet, ReaderRegistry,
        http::HttpClient,
        login::{Endpoints, OpenAiLogin},
    },
    research,
    session::{self, ReadOnlySession, SessionError, SessionOwnership, initialize, turn_loop},
    session_debug_log, session_plan, skills,
    store::{LazyDatabase, SessionDatabase, SessionId, TimestampMs, connect},
    tools::{ToolPolicy, approval, edit, results, tasks},
    workflows,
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
    extensions::register_user(&mut models);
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
    DeclaredProvider::new(declaration, credentials, catalog, HttpClient::new(), login_flows)
}

pub fn build_provider_factory(
    providers: ProviderSet,
    credentials: CredentialStore,
    catalog: CatalogFetcher,
    login: OpenAiLogin,
) -> provider::ProviderFactory {
    provider::ProviderFactory::new(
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
) -> provider::ProviderFactory {
    provider::ProviderFactory::new(providers, credentials, catalog, login_flows, HttpClient::new())
}

pub fn extension_config_keys(extensions: &extensions::LoadedExtensions) -> Vec<KeyEntry> {
    extensions::config_keys(extensions)
}

/// Builds a decision provider for one declaration.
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
    ConfigurationWriter::open(project.database, user.database, keys, configuration_families()).await
}

/// The typed project-grant store over the shared project connection.
pub fn open_project_grants(project: ProjectDatabase) -> approval::ProjectGrantStore {
    approval::ProjectGrantStore::new(project.database)
}

pub fn open_auto_study_store(project: ProjectDatabase) -> approval::AutoStudyStore {
    approval::AutoStudyStore::new(project.database)
}

pub fn open_trust_store(project: ProjectDatabase) -> extensions::manifest::TrustStore {
    extensions::manifest::TrustStore::new(project.database)
}

pub fn open_user_install_store(user: &UserDatabase) -> extensions::InstallStore {
    extensions::InstallStore::new(user.database.clone(), extensions::InstallScope::User)
}

pub fn open_project_install_store(project: &ProjectDatabase) -> extensions::InstallStore {
    extensions::InstallStore::new(project.database.clone(), extensions::InstallScope::Project)
}

pub fn scaffold_extension(
    directory: &Path,
    explicit_name: Option<&str>,
) -> Result<extensions::ScaffoldPlan, extensions::InstallError> {
    let plan = extensions::install::plan_scaffold(directory, explicit_name)?;
    extensions::install::write_scaffold(&plan)?;
    Ok(plan)
}

#[allow(clippy::too_many_arguments)]
pub async fn install_extension(
    workspace_root: &Path,
    home: &Path,
    cwd: &Path,
    scope: extensions::InstallScope,
    raw_source: &str,
    user: &UserDatabase,
    project: &ProjectDatabase,
    now: TimestampMs,
) -> Result<extensions::InstallRecord, extensions::InstallError> {
    let store = match scope {
        extensions::InstallScope::User => open_user_install_store(user),
        extensions::InstallScope::Project => open_project_install_store(project),
    };
    extensions::install::install_extension(
        workspace_root,
        home,
        cwd,
        scope,
        raw_source,
        &store,
        now,
    )
    .await
}

pub async fn list_extensions(
    workspace_root: &Path,
    home: &Path,
    user: &UserDatabase,
    project: &ProjectDatabase,
) -> Result<Vec<extensions::ListedExtension>, extensions::InstallError> {
    let user_store = open_user_install_store(user);
    let project_store = open_project_install_store(project);
    let trust_store = open_trust_store(project.clone());
    extensions::install::list_extensions(
        workspace_root,
        home,
        &user_store,
        &project_store,
        &trust_store,
    )
    .await
}

pub async fn remove_extension(
    workspace_root: &Path,
    home: &Path,
    scope: extensions::InstallScope,
    target: &str,
    user: &UserDatabase,
    project: &ProjectDatabase,
) -> Result<String, extensions::InstallError> {
    let store = match scope {
        extensions::InstallScope::User => open_user_install_store(user),
        extensions::InstallScope::Project => open_project_install_store(project),
    };
    let trust_store = open_trust_store(project.clone());
    extensions::install::remove_extension(
        workspace_root,
        home,
        scope,
        target,
        &store,
        &trust_store,
    )
    .await
}

pub fn copy_extension(
    workspace_root: &Path,
    home: &Path,
    scope: extensions::InstallScope,
    source_name: &str,
    as_name: Option<&str>,
) -> Result<extensions::CopyResult, extensions::InstallError> {
    extensions::install::copy_extension(workspace_root, home, scope, source_name, as_name)
}

pub async fn sync_extensions(
    workspace_root: &Path,
    home: &Path,
    scope: extensions::InstallScope,
    target_name: Option<&str>,
    user: &UserDatabase,
    project: &ProjectDatabase,
    now: TimestampMs,
) -> Result<Vec<extensions::SyncEntry>, extensions::InstallError> {
    let store = match scope {
        extensions::InstallScope::User => open_user_install_store(user),
        extensions::InstallScope::Project => open_project_install_store(project),
    };
    extensions::install::sync_extensions(workspace_root, home, scope, target_name, &store, now)
        .await
}

pub fn diff_extension(
    workspace_root: &Path,
    home: &Path,
    scope: extensions::InstallScope,
    name: &str,
) -> Result<String, extensions::InstallError> {
    extensions::install::diff_extension(workspace_root, home, scope, name)
}

pub async fn revert_extension(
    workspace_root: &Path,
    home: &Path,
    scope: extensions::InstallScope,
    name: &str,
    project: &ProjectDatabase,
) -> Result<String, extensions::InstallError> {
    let trust_store = open_trust_store(project.clone());
    extensions::install::revert_extension(workspace_root, home, scope, name, &trust_store).await
}

pub async fn verify_extension_directory(
    directory: &Path,
    is_project: bool,
) -> Result<extensions::VerifyReport, extensions::InstallError> {
    extensions::install::verify_extension_directory(directory, is_project).await
}

pub fn discover_skills(workspace_root: &Path, home: Option<&Path>) -> skills::SkillCatalog {
    skills::discover(workspace_root, home)
}

pub fn load_skill(
    workspace_root: &Path,
    home: Option<&Path>,
    name: &str,
) -> Option<skills::SkillDocument> {
    skills::load_skill(workspace_root, home, name)
}

/// Lists the workspace's sessions for the picker, newest first, without
/// loading full histories or creating files.
/// Opens a session for reading without ownership: the child view reads a
/// running child's records while its runner keeps the ownership guard.
pub fn session_exists(workspace_root: &Path, id: &SessionId) -> bool {
    sessions_directory(workspace_root)
        .join(format!("{}.db", id.as_str()))
        .is_file()
}

pub async fn open_read_only_existing_session(
    workspace_root: &Path,
    id: &SessionId,
) -> Result<Option<ReadOnlySession>, SessionError> {
    if !session_exists(workspace_root, id) {
        return Ok(None);
    }
    let session = open_read_only_session(&sessions_directory(workspace_root), id).await?;
    Ok(Some(session))
}

pub async fn open_read_only_session(
    sessions_directory: &Path,
    id: &SessionId,
) -> Result<ReadOnlySession, SessionError> {
    let database = open_session(sessions_directory, id, TimestampMs(0)).await?;
    Ok(ReadOnlySession::new(database))
}

pub async fn list_sessions(workspace_root: &Path) -> Vec<session::SessionListing> {
    session::list_sessions(&sessions_directory(workspace_root)).await
}

pub async fn list_research_runs(workspace_root: &Path) -> Vec<research::ResearchListing> {
    research::list_research_runs(workspace_root).await
}

pub async fn read_research_passage(
    workspace_root: &Path,
    run_id: &research::ResearchRunId,
    passage_id: &research::PassageId,
) -> Result<research::RetainedPassage, research::ResearchError> {
    research::read_retained_passage(workspace_root, run_id, passage_id).await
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
    capabilities: turn_loop::SessionCapabilities,
    now: TimestampMs,
) -> Result<turn_loop::SessionRunner, turn_loop::TurnLoopError> {
    open_runner_with_policy(workspace_root, project, id, capabilities, ToolPolicy::Normal, now).await
}

pub async fn open_headless_runner(
    workspace_root: &Path,
    project: ProjectDatabase,
    id: &SessionId,
    capabilities: turn_loop::SessionCapabilities,
    allow_mutations: bool,
    now: TimestampMs,
) -> Result<turn_loop::SessionRunner, turn_loop::TurnLoopError> {
    open_runner_with_policy(
        workspace_root,
        project,
        id,
        capabilities,
        ToolPolicy::Headless { allow_mutations },
        now,
    )
    .await
}

async fn open_runner_with_policy(
    workspace_root: &Path,
    project: ProjectDatabase,
    id: &SessionId,
    capabilities: turn_loop::SessionCapabilities,
    policy: ToolPolicy,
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
    let (extensions, extension_credentials, extension_manager) = match &capabilities.extensions {
        Some(request) => {
            let loaded = extensions::load(
                workspace_root,
                &request.home,
                &request.explicit_paths,
                project.database.clone(),
                request.trust.as_ref(),
                Arc::clone(&interrupt),
                now,
            )
            .await;
            let credentials = open_credential_store(open_auth_database(&request.home));
            let user_db = open_user_database(&request.home);
            let manager = Arc::new(extensions::ExtensionManagerTool::new(
                workspace_root.to_path_buf(),
                request.home.clone(),
                open_user_install_store(&user_db),
                open_project_install_store(&project),
                open_trust_store(project.clone()),
            ));
            (loaded, Some(credentials), Some(manager))
        }
        None => (
            extensions::LoadedExtensions {
                extensions: Vec::new(),
                errors: Vec::new(),
            },
            None,
            None,
        ),
    };
    let child_opener: turn_loop::ChildDatabaseOpener = {
        let sessions_directory = sessions_directory.clone();
        Arc::new(move |id, now| {
            let sessions_directory = sessions_directory.clone();
            Box::pin(async move { open_session(&sessions_directory, &id, now).await })
        })
    };
    let engine = match policy {
        ToolPolicy::Headless { allow_mutations } => turn_loop::SessionEngine::assemble_headless(
            workspace_root.to_path_buf(),
            database,
            ownership,
            capabilities,
            approval::ProjectGrantStore::new(project.database),
            extensions,
            extension_credentials,
            extension_manager,
            interrupt,
            child_opener,
            allow_mutations,
        ),
        _ => turn_loop::SessionEngine::assemble(
            workspace_root.to_path_buf(),
            database,
            ownership,
            capabilities,
            approval::ProjectGrantStore::new(project.database),
            extensions,
            extension_credentials,
            extension_manager,
            interrupt,
            child_opener,
        ),
    };
    let runner = turn_loop::SessionRunner::new(engine);
    runner.reconcile_background_tasks(now).await?;
    runner.reconcile_children(now).await?;
    runner.reconcile_workflows(now).await?;
    Ok(runner)
}

fn configuration_keys() -> Vec<KeyEntry> {
    let mut keys = configuration::config_keys();
    keys.extend(agents::keys::config_keys());
    keys.extend(agents::external::keys::config_keys());
    keys.extend(workflows::config_keys());
    keys.extend(research::config_keys());
    keys.extend(approval::config_keys());
    keys.extend(provider::keys::config_keys());
    keys.extend(edit::config_keys());
    keys.extend(tasks::keys::config_keys());
    keys.extend(session_debug_log::config_keys());
    #[cfg(feature = "sandbox")]
    keys.extend(crate::sandbox::keys::config_keys());
    keys
}

fn configuration_families() -> Vec<configuration::KeyFamily> {
    let mut families = configuration::config_families();
    families.extend(agents::external::keys::config_families());
    families
}

fn session_models() -> toasty::ModelSet {
    let mut set = toasty::ModelSet::new();
    session::register(&mut set);
    entry_tree::register(&mut set);
    input_admission::register(&mut set);
    session_plan::register(&mut set);
    turn_loop::register(&mut set);
    results::register(&mut set);
    tasks::register(&mut set);
    approval::register_session(&mut set);
    approval::register_decisions(&mut set);
    agents::register(&mut set);
    workflows::register(&mut set);
    set
}
