use std::io::{self, BufRead, IsTerminal};

use lh_core::api::{
    config::WriteScope,
    mcp::{McpServerSecrets, McpServerStore, SecretsOfRemovedServer},
};
use rust_i18n::t;

use crate::{engine::now_ms, terminal::read_hidden_line};

use super::strings::{
    MCP_NOT_CONFIGURED, MCP_SECRET_CANCELLED, MCP_SECRET_EMPTY, MCP_SECRET_MISSING,
    MCP_SECRET_PROMPT, MCP_SECRET_REMOVED, MCP_SECRET_STORED, MCP_SECRET_UNUSED, MCP_SECRETS_KEPT,
    MCP_SECRETS_REMOVED,
};

pub(super) async fn store_secret(
    servers: &McpServerStore,
    secrets: &McpServerSecrets,
    server: &str,
    secret: &str,
) -> Result<String, String> {
    let definitions = servers
        .definitions_in_every_scope(server)
        .await
        .map_err(|error| error.to_string())?;
    if definitions.is_empty() {
        return Err(t!(MCP_NOT_CONFIGURED, name = server).to_string());
    }
    let value = read_secret_value(server, secret)?;
    secrets
        .store(server, secret, &value, now_ms())
        .await
        .map_err(|error| error.to_string())?;
    let stored = t!(MCP_SECRET_STORED, secret = secret, server = server).to_string();
    if definitions
        .iter()
        .any(|definition| definition.uses_secret(secret))
    {
        return Ok(stored);
    }
    let unused = t!(MCP_SECRET_UNUSED, secret = secret, server = server);
    Ok(format!("{stored}\n{unused}"))
}

pub(super) async fn remove_secret(
    secrets: &McpServerSecrets,
    server: &str,
    secret: &str,
) -> Result<String, String> {
    let removed = secrets
        .remove(server, secret)
        .await
        .map_err(|error| error.to_string())?;
    if !removed {
        return Err(t!(MCP_SECRET_MISSING, secret = secret, server = server).to_string());
    }
    Ok(t!(MCP_SECRET_REMOVED, secret = secret, server = server).to_string())
}

pub(super) async fn clean_up_after_server_removal(
    servers: &McpServerStore,
    secrets: &McpServerSecrets,
    server: &str,
    removed_from: WriteScope,
) -> Result<Option<String>, String> {
    let secrets_after_removal = secrets
        .clean_up_after_server_removal(servers, server, removed_from)
        .await
        .map_err(|error| error.to_string())?;
    Ok(match secrets_after_removal {
        SecretsOfRemovedServer::Kept(names) if !names.is_empty() => {
            Some(t!(MCP_SECRETS_KEPT, server = server, names = names.join(", ")).to_string())
        }
        SecretsOfRemovedServer::Removed(names) if !names.is_empty() => {
            Some(t!(MCP_SECRETS_REMOVED, names = names.join(", ")).to_string())
        }
        SecretsOfRemovedServer::Kept(_) | SecretsOfRemovedServer::Removed(_) => None,
    })
}
fn read_secret_value(server: &str, secret: &str) -> Result<String, String> {
    let entered = if io::stdin().is_terminal() {
        let prompt = t!(MCP_SECRET_PROMPT, secret = secret, server = server);
        read_hidden_line(&prompt)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| t!(MCP_SECRET_CANCELLED).to_string())?
    } else {
        let mut line = String::new();
        io::stdin()
            .lock()
            .read_line(&mut line)
            .map_err(|error| error.to_string())?;
        line
    };
    match entered.trim() {
        "" => Err(t!(MCP_SECRET_EMPTY).to_string()),
        value => Ok(value.to_owned()),
    }
}
