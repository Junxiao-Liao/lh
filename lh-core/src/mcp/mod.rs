mod catalog;
mod error;
mod http;
mod manager;
mod orm;
mod protocol;
mod sandbox_lua;
mod secrets;
mod stdio;
mod store;
mod strings;
mod tools;
mod types;

pub(crate) use catalog::COMPACT_TOOL_THRESHOLD;
pub use catalog::{CachedServerCatalog, McpCatalogCache};
pub use error::McpError;
pub use manager::{McpCallContext, McpClientManager};
pub use secrets::{McpServerSecrets, SecretsOfRemovedServer};
pub use store::{McpServerStore, parse_mcp_json_servers};
pub use tools::{McpCallTool, McpRunTool, McpSearchTool};
pub(crate) use tools::{configured_idle_timeout, default_trust_decider};
pub(crate) use types::{DEFAULT_IDLE_TIMEOUT_SECS, DEFAULT_MAX_SUB_CALLS, MAX_SUB_CALLS_LIMIT};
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
