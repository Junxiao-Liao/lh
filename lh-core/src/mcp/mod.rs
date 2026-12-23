mod catalog;
mod http;
mod manager;
mod orm;
mod protocol;
mod sandbox_lua;
mod stdio;
mod store;
mod strings;
mod tools;
mod types;

pub use catalog::{
    COMPACT_TOOL_THRESHOLD, CachedServerCatalog, DEFAULT_SEARCH_LIMIT, MAX_SEARCH_LIMIT,
    McpCatalogCache, search_catalog,
};
pub use manager::{McpCallContext, McpClientManager};
pub use sandbox_lua::{
    DEFAULT_TIMEOUT_MS, MAX_OUTPUT_BYTES, MAX_TIMEOUT_MS, MCP_LUA_INSTRUCTION_BUDGET,
    MCP_LUA_MEMORY_LIMIT, run_mcp_lua,
};
pub use store::{McpServerStore, parse_mcp_json_servers};
pub use tools::{McpCallTool, McpRunTool, McpSearchTool, default_trust_decider};
pub use types::{
    DEFAULT_IDLE_TIMEOUT_SECS, DEFAULT_MAX_SUB_CALLS, MAX_IDLE_TIMEOUT_SECS, MAX_SUB_CALLS_LIMIT,
    McpError, McpServerConfig, McpServerSummary, McpToolCallResult, McpToolDescriptor,
    McpTransportKind, validate_server_name,
};

pub(crate) fn register_project(models: &mut toasty::ModelSet) {
    orm::register(models);
}

pub(crate) fn register_user(models: &mut toasty::ModelSet) {
    orm::register(models);
}
