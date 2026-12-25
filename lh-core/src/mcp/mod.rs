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
pub use catalog::{
    CachedServerCatalog, DEFAULT_SEARCH_LIMIT, MAX_SEARCH_LIMIT, McpCatalogCache, search_catalog,
};
pub use error::McpError;
pub use manager::{McpCallContext, McpClientManager};
pub use sandbox_lua::{
    MAX_OUTPUT_BYTES, MAX_TIMEOUT_MS, MCP_LUA_INSTRUCTION_BUDGET, MCP_LUA_MEMORY_LIMIT,
};
pub use secrets::{McpServerSecrets, SecretsOfRemovedServer};
pub use store::{McpServerStore, parse_mcp_json_servers};
pub use tools::{McpCallTool, McpRunTool, McpSearchTool};
pub(crate) use tools::{configured_idle_timeout, default_trust_decider};
pub use types::{
    DEFAULT_IDLE_TIMEOUT_SECS, DEFAULT_MAX_SUB_CALLS, INHERITED_IDLE_TIMEOUT_SECS,
    MAX_IDLE_TIMEOUT_SECS, MAX_SUB_CALLS_LIMIT, MIN_IDLE_TIMEOUT_SECS, McpServerConfig,
    McpServerSummary, McpToolCallResult, McpToolDescriptor, McpTransportKind, UnavailableServer,
    validate_server_name,
};

pub(crate) fn register_project(models: &mut toasty::ModelSet) {
    orm::register(models);
}

pub(crate) fn register_user(models: &mut toasty::ModelSet) {
    orm::register(models);
}
