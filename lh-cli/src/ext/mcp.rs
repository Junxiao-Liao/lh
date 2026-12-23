use std::{collections::BTreeMap, path::Path};

use lh_core::api::config::WriteScope;
use lh_core::api::mcp::{
    DEFAULT_IDLE_TIMEOUT_SECS, McpServerConfig, McpTransportKind, parse_mcp_json_servers,
};
use lh_core::bootstrap;
use rust_i18n::t;

use crate::engine::now_ms;

use super::strings::{
    MCP_ADDED, MCP_DISABLED, MCP_EMPTY, MCP_ENABLED, MCP_IMPORT_EMPTY, MCP_IMPORTED, MCP_NOT_FOUND,
    MCP_REMOVED, MCP_SERVER_LINE,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpSubcommand {
    List,
    Add {
        name: String,
        scope: WriteScope,
        transport: Option<McpTransportKind>,
        command: Option<String>,
        args: Vec<String>,
        env: BTreeMap<String, String>,
        cwd: Option<String>,
        url: Option<String>,
        headers: BTreeMap<String, String>,
        enabled: bool,
        idle_timeout_secs: u64,
        description: Option<String>,
    },
    Remove {
        name: String,
        scope: WriteScope,
    },
    Enable {
        name: String,
        scope: WriteScope,
    },
    Disable {
        name: String,
        scope: WriteScope,
    },
    Import {
        path: String,
        scope: WriteScope,
    },
}

pub(super) async fn run_mcp_subcommand(
    subcommand: McpSubcommand,
    cwd: &Path,
    home: &Path,
) -> Result<String, String> {
    let workspace_root = lh_core::api::project_state::resolve_workspace_root(cwd)
        .unwrap_or_else(|_| cwd.to_path_buf());
    let project = bootstrap::open_project_database(&workspace_root);
    let user = bootstrap::open_user_database(home);
    let store = bootstrap::open_mcp_server_store(&project, &user);
    match subcommand {
        McpSubcommand::List => {
            let servers = store
                .list_merged()
                .await
                .map_err(|error| error.to_string())?;
            if servers.is_empty() {
                return Ok(t!(MCP_EMPTY).to_string());
            }
            let lines: Vec<String> = servers
                .into_iter()
                .map(|server| {
                    let state = if server.enabled { "on" } else { "off" };
                    let target = match server.transport {
                        McpTransportKind::Stdio => {
                            let cmd = server.command.as_deref().unwrap_or("");
                            if server.args.is_empty() {
                                cmd.to_owned()
                            } else {
                                format!("{cmd} {}", server.args.join(" "))
                            }
                        }
                        McpTransportKind::Http => server.url.clone().unwrap_or_default(),
                    };
                    t!(
                        MCP_SERVER_LINE,
                        name = server.name.as_str(),
                        state = state,
                        transport = server.transport.as_str(),
                        scope = server.scope.as_str(),
                        target = target.as_str()
                    )
                    .to_string()
                })
                .collect();
            Ok(lines.join("\n"))
        }
        McpSubcommand::Add {
            name,
            scope,
            transport,
            command,
            args,
            env,
            cwd,
            url,
            headers,
            enabled,
            idle_timeout_secs,
            description,
        } => {
            if scope == WriteScope::Project {
                lh_core::api::project_state::ensure_state_tree(&workspace_root)
                    .map_err(|error| error.to_string())?;
            }
            let resolved_transport = match transport {
                Some(kind) => kind,
                None if url.is_some() => McpTransportKind::Http,
                None => McpTransportKind::Stdio,
            };
            let config = McpServerConfig {
                name: name.clone(),
                transport: resolved_transport,
                command,
                args,
                env,
                cwd,
                url,
                headers,
                enabled,
                idle_timeout_secs: if idle_timeout_secs == 0 {
                    DEFAULT_IDLE_TIMEOUT_SECS
                } else {
                    idle_timeout_secs
                },
                description,
                scope,
                updated_at_ms: now_ms(),
            };
            store
                .put(scope, &config, now_ms())
                .await
                .map_err(|error| error.to_string())?;
            Ok(t!(
                MCP_ADDED,
                name = name.as_str(),
                transport = resolved_transport.as_str(),
                scope = scope.as_str()
            )
            .to_string())
        }
        McpSubcommand::Remove { name, scope } => {
            let removed = store
                .remove(scope, &name)
                .await
                .map_err(|error| error.to_string())?;
            if !removed {
                return Err(
                    t!(MCP_NOT_FOUND, name = name.as_str(), scope = scope.as_str()).to_string(),
                );
            }
            Ok(t!(MCP_REMOVED, name = name.as_str(), scope = scope.as_str()).to_string())
        }
        McpSubcommand::Enable { name, scope } => {
            let updated = store
                .set_enabled(scope, &name, true, now_ms())
                .await
                .map_err(|error| error.to_string())?;
            if !updated {
                return Err(
                    t!(MCP_NOT_FOUND, name = name.as_str(), scope = scope.as_str()).to_string(),
                );
            }
            Ok(t!(MCP_ENABLED, name = name.as_str(), scope = scope.as_str()).to_string())
        }
        McpSubcommand::Disable { name, scope } => {
            let updated = store
                .set_enabled(scope, &name, false, now_ms())
                .await
                .map_err(|error| error.to_string())?;
            if !updated {
                return Err(
                    t!(MCP_NOT_FOUND, name = name.as_str(), scope = scope.as_str()).to_string(),
                );
            }
            Ok(t!(MCP_DISABLED, name = name.as_str(), scope = scope.as_str()).to_string())
        }
        McpSubcommand::Import { path, scope } => {
            if scope == WriteScope::Project {
                lh_core::api::project_state::ensure_state_tree(&workspace_root)
                    .map_err(|error| error.to_string())?;
            }
            let content = std::fs::read_to_string(&path).map_err(|error| error.to_string())?;
            let now = now_ms();
            let servers =
                parse_mcp_json_servers(&content, scope, now).map_err(|error| error.to_string())?;
            if servers.is_empty() {
                return Ok(t!(MCP_IMPORT_EMPTY).to_string());
            }
            let mut names = Vec::with_capacity(servers.len());
            for server in &servers {
                store
                    .put(scope, server, now)
                    .await
                    .map_err(|error| error.to_string())?;
                names.push(server.name.as_str());
            }
            Ok(t!(
                MCP_IMPORTED,
                count = names.len().to_string(),
                scope = scope.as_str(),
                names = names.join(", ").as_str()
            )
            .to_string())
        }
    }
}
