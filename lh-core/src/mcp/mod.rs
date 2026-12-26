mod catalog;
mod error;
mod http;
mod import;
mod manager;
mod orm;
mod protocol;
mod sandbox_lua;
mod secrets;
mod server_stderr;
mod stdio;
mod store;
mod strings;
mod tools;
mod types;

pub(crate) use catalog::COMPACT_TOOL_THRESHOLD;
pub use catalog::{CachedServerCatalog, McpCatalogCache};
pub use error::McpError;
pub use import::{McpServerImport, RenamedServer, parse_mcp_json_servers};
pub use manager::{McpCallContext, McpClientManager};
pub use secrets::{McpServerSecrets, SecretsOfRemovedServer};
pub use store::McpServerStore;
pub(crate) use tools::{
    McpToolSetup, configured_idle_timeout, configured_max_sub_calls, default_trust_decider,
    mcp_tools,
};
pub use types::{
    INHERITED_IDLE_TIMEOUT_SECS, McpServerConfig, McpServerSummary, McpToolCallResult,
    McpToolDescriptor, McpTransportKind, UnavailableServer, validate_server_name,
};

pub(crate) fn register_project(models: &mut toasty::ModelSet) {
    orm::register(models);
}

pub(crate) fn register_user(models: &mut toasty::ModelSet) {
    orm::register(models);
}
