mod extension_ops;
mod registry;
mod session_open;
mod workspace_runtime;

pub use extension_ops::{
    ExtensionInstaller, InstallExtensionRequest, SyncExtensionsRequest, copy_extension,
    diff_extension, discover_skills, install_extension, list_deep_research_runs, list_extensions,
    load_skill, locate_extension, read_deep_research_passage, remove_extension, revert_extension,
    scaffold_extension, scaffold_starter_extension, sync_extensions, verify_extension_directory,
};
pub use session_open::{
    fork_session, list_sessions, open_headless_runner, open_read_only_existing_session,
    open_read_only_session, open_runner, open_session, open_shared_session_database,
    session_exists, wait_session_ownership_released,
};
pub use workspace_runtime::{
    AuthDatabase, LoadExtensionsRequest, ProjectDatabase, UserDatabase, WorkspaceRuntime,
    WorkspaceRuntimeConfig, build_catalog_fetcher, build_decision_provider, build_login_registry,
    build_openai_login, build_provider, build_provider_factory, build_provider_factory_with_flows,
    build_provider_set, build_provider_with_flows, extension_config_keys,
    initialize_config_database, load_extensions, open_auth_database, open_catalog_store,
    open_configuration_writer, open_credential_store, open_extension_state_store,
    open_mcp_server_store, open_model_protocol_store, open_project_database, open_project_grants,
    open_project_install_store, open_stored_project_database, open_trust_store, open_user_database,
    open_user_install_store,
};
