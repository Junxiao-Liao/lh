mod backend_support;
mod cli_help;
mod cli_manage;
mod command_backends;
mod enable_apply;
mod fetch_search;
mod large_and_slow_work;
mod mcp_connections;
#[cfg(unix)]
mod mcp_crash;
mod mcp_import;
mod mcp_lazy;
mod mcp_lua_codemode;
mod mcp_search_failures;
mod mcp_secrets;
#[cfg(unix)]
mod mcp_server_behaviour;
mod rest_backends;
mod searxncrawl_backend;
mod tool_conditions;
