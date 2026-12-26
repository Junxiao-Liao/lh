use std::{collections::BTreeMap, path::Path};

use lh_core::api::config::WriteScope;
use lh_core::api::mcp::{
    INHERITED_IDLE_TIMEOUT_SECS, McpServerConfig, McpServerSecrets, McpServerStore,
    McpTransportKind, parse_mcp_json_servers,
};
use lh_core::bootstrap;
use rust_i18n::t;

use crate::engine::now_ms;

use super::mcp_secret;
use super::strings::{
    MCP_ADDED, MCP_DISABLED, MCP_EMPTY, MCP_ENABLED, MCP_IMPORT_EMPTY, MCP_IMPORT_RENAMED,
    MCP_IMPORT_SKIPPED, MCP_IMPORTED, MCP_NOT_FOUND, MCP_REMOVED, MCP_SERVER_LINE, MCP_UNREADABLE,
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
        idle_timeout_secs: Option<u64>,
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
    StoreSecret {
        server: String,
        secret: String,
    },
    RemoveSecret {
        server: String,
        secret: String,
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
    let secrets = McpServerSecrets::new(bootstrap::open_credential_store(
        bootstrap::open_auth_database(home),
    ));
    match subcommand {
        McpSubcommand::List => run_mcp_list(&store).await,
        McpSubcommand::Add { .. } => run_mcp_add(&store, &workspace_root, subcommand).await,
        McpSubcommand::Remove { name, scope } => {
            run_mcp_remove(&store, &secrets, scope, &name).await
        }
        McpSubcommand::Enable { name, scope } => {
            set_mcp_enabled(&store, scope, &name, true, MCP_ENABLED).await
        }
        McpSubcommand::Disable { name, scope } => {
            set_mcp_enabled(&store, scope, &name, false, MCP_DISABLED).await
        }
        McpSubcommand::Import { path, scope } => {
            run_mcp_import(&store, &workspace_root, &path, scope).await
        }
        McpSubcommand::StoreSecret { server, secret } => {
            mcp_secret::store_secret(&store, &secrets, &server, &secret).await
        }
        McpSubcommand::RemoveSecret { server, secret } => {
            mcp_secret::remove_secret(&secrets, &server, &secret).await
        }
    }
}

async fn run_mcp_remove(
    store: &McpServerStore,
    secrets: &McpServerSecrets,
    scope: WriteScope,
    name: &str,
) -> Result<String, String> {
    let removed = store
        .remove(scope, name)
        .await
        .map_err(|error| error.to_string())?;
    if !removed {
        return Err(t!(MCP_NOT_FOUND, name = name, scope = scope.as_str()).to_string());
    }
    let report = t!(MCP_REMOVED, name = name, scope = scope.as_str()).to_string();
    let secret_report =
        mcp_secret::clean_up_after_server_removal(store, secrets, name, scope).await?;
    Ok(match secret_report {
        Some(secret_report) => format!("{report}\n{secret_report}"),
        None => report,
    })
}

async fn set_mcp_enabled(
    store: &McpServerStore,
    scope: WriteScope,
    name: &str,
    enabled: bool,
    ok_key: &str,
) -> Result<String, String> {
    let updated = store
        .set_enabled(scope, name, enabled, now_ms())
        .await
        .map_err(|error| error.to_string())?;
    if !updated {
        return Err(t!(MCP_NOT_FOUND, name = name, scope = scope.as_str()).to_string());
    }
    Ok(t!(ok_key, name = name, scope = scope.as_str()).to_string())
}

async fn run_mcp_list(store: &McpServerStore) -> Result<String, String> {
    let servers = store
        .list_merged()
        .await
        .map_err(|error| error.to_string())?;
    let unreadable = store
        .list_unreadable()
        .await
        .map_err(|error| error.to_string())?;
    if servers.is_empty() && unreadable.is_empty() {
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
        .chain(unreadable.into_iter().map(|server| {
            t!(MCP_UNREADABLE, name = server.server, reason = server.reason).to_string()
        }))
        .collect();
    Ok(lines.join("\n"))
}

async fn run_mcp_add(
    store: &McpServerStore,
    workspace_root: &Path,
    subcommand: McpSubcommand,
) -> Result<String, String> {
    let McpSubcommand::Add {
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
    } = subcommand
    else {
        return Ok(String::new());
    };
    if scope == WriteScope::Project {
        lh_core::api::project_state::ensure_state_tree(workspace_root)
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
        idle_timeout_secs: idle_timeout_secs.unwrap_or(INHERITED_IDLE_TIMEOUT_SECS),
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

async fn run_mcp_import(
    store: &McpServerStore,
    workspace_root: &Path,
    path: &str,
    scope: WriteScope,
) -> Result<String, String> {
    if scope == WriteScope::Project {
        lh_core::api::project_state::ensure_state_tree(workspace_root)
            .map_err(|error| error.to_string())?;
    }
    let content = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let now = now_ms();
    let import = parse_mcp_json_servers(&content, scope, now).map_err(|error| error.to_string())?;
    let skipped = (!import.skipped.is_empty()).then(|| {
        let reasons: Vec<String> = import.skipped.iter().map(ToString::to_string).collect();
        t!(MCP_IMPORT_SKIPPED, servers = reasons.join("\n")).to_string()
    });
    if import.servers.is_empty() {
        return skipped.map_or_else(|| Ok(t!(MCP_IMPORT_EMPTY).to_string()), Err);
    }
    let mut names = Vec::with_capacity(import.servers.len());
    for server in &import.servers {
        store
            .put(scope, server, now)
            .await
            .map_err(|error| error.to_string())?;
        names.push(server.name.as_str());
    }
    let imported = t!(
        MCP_IMPORTED,
        scope = scope.as_str(),
        names = names.join(", ").as_str()
    )
    .to_string();
    let renamed = import.renamed.iter().map(|server| {
        t!(
            MCP_IMPORT_RENAMED,
            name_in_file = server.name_in_file,
            name = server.name
        )
        .to_string()
    });
    Ok([imported]
        .into_iter()
        .chain(renamed)
        .chain(skipped)
        .collect::<Vec<_>>()
        .join("\n"))
}
