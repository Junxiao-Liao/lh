#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

#[path = "extensions/backend_support.rs"]
mod backend_support;
#[path = "extensions/cli_help.rs"]
mod cli_help;
#[path = "extensions/cli_manage.rs"]
mod cli_manage;
#[path = "extensions/command_backends.rs"]
mod command_backends;
#[path = "extensions/enable_apply.rs"]
mod enable_apply;
#[path = "extensions/fetch_search.rs"]
mod fetch_search;
#[path = "extensions/large_and_slow_work.rs"]
mod large_and_slow_work;
#[path = "extensions/mcp_connections.rs"]
mod mcp_connections;
#[cfg(unix)]
#[path = "extensions/mcp_crash.rs"]
mod mcp_crash;
#[path = "extensions/mcp_import.rs"]
mod mcp_import;
#[path = "extensions/mcp_lazy.rs"]
mod mcp_lazy;
#[path = "extensions/mcp_lua_codemode.rs"]
mod mcp_lua_codemode;
#[path = "extensions/mcp_search_failures.rs"]
mod mcp_search_failures;
#[path = "extensions/mcp_secrets.rs"]
mod mcp_secrets;
#[cfg(unix)]
#[path = "extensions/mcp_server_behaviour.rs"]
mod mcp_server_behaviour;
#[path = "extensions/rest_backends.rs"]
mod rest_backends;
#[path = "extensions/searxncrawl_backend.rs"]
mod searxncrawl_backend;
#[path = "extensions/tool_conditions.rs"]
mod tool_conditions;
