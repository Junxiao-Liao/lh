use std::io::{self, BufRead, IsTerminal};

use lh_core::api::{
    config::WriteScope,
    mcp::{McpServerConfig, McpServerSecrets, McpServerStore},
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
    let definitions = definitions_in_every_scope(servers, server).await?;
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
    if !definitions_in_every_scope(servers, server)
        .await?
        .is_empty()
    {
        return Ok(None);
    }
    let names = secrets
        .names(server)
        .await
        .map_err(|error| error.to_string())?;
    if names.is_empty() {
        return Ok(None);
    }
    let listed = names.join(", ");
    if removed_from == WriteScope::Project {
        let kept = t!(MCP_SECRETS_KEPT, server = server, names = listed.as_str());
        return Ok(Some(kept.to_string()));
    }
    for name in &names {
        secrets
            .remove(server, name)
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(Some(
        t!(MCP_SECRETS_REMOVED, names = listed.as_str()).to_string(),
    ))
}

async fn definitions_in_every_scope(
    servers: &McpServerStore,
    server: &str,
) -> Result<Vec<McpServerConfig>, String> {
    let mut definitions = Vec::new();
    for scope in [WriteScope::Project, WriteScope::Global] {
        let in_scope = servers
            .list_scope(scope)
            .await
            .map_err(|error| error.to_string())?;
        definitions.extend(
            in_scope
                .into_iter()
                .filter(|definition| definition.name == server),
        );
    }
    Ok(definitions)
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
