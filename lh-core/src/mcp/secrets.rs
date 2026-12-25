use crate::{
    configuration::WriteScope,
    provider::{Credential, CredentialStore, Secret},
    store::TimestampMs,
};

use super::{error::McpError, store::McpServerStore, types::McpServerConfig};

const SECRET_OPENING: &str = "{{secret:";
const SECRET_CLOSING: &str = "}}";
const VARIABLE_OPENING: &str = "${";
const VARIABLE_CLOSING: &str = "}";
const EXTENSION_SECRET_OWNER: &str = "ext:mcp";

pub enum SecretsOfRemovedServer {
    Kept(Vec<String>),
    Removed(Vec<String>),
}

#[derive(Clone)]
pub struct McpServerSecrets {
    credentials: CredentialStore,
}

impl McpServerSecrets {
    pub fn new(credentials: CredentialStore) -> Self {
        Self { credentials }
    }

    pub async fn store(
        &self,
        server_name: &str,
        secret_name: &str,
        value: &str,
        now: TimestampMs,
    ) -> Result<(), McpError> {
        let credential = Credential::ApiKey {
            api_key: Secret::new(value),
        };
        self.credentials
            .put(&secret_owner(server_name), secret_name, &credential, now)
            .await
            .map_err(store_failure)
    }

    pub async fn remove(&self, server_name: &str, secret_name: &str) -> Result<bool, McpError> {
        let stored = self.names(server_name).await?;
        if !stored.iter().any(|name| name == secret_name) {
            return Ok(false);
        }
        self.credentials
            .delete(&secret_owner(server_name), secret_name)
            .await
            .map_err(store_failure)?;
        Ok(true)
    }

    pub async fn clean_up_after_server_removal(
        &self,
        servers: &McpServerStore,
        server_name: &str,
        removed_from: WriteScope,
    ) -> Result<SecretsOfRemovedServer, McpError> {
        if !servers
            .definitions_in_every_scope(server_name)
            .await?
            .is_empty()
        {
            return Ok(SecretsOfRemovedServer::Kept(Vec::new()));
        }
        let names = self.names(server_name).await?;
        if removed_from == WriteScope::Project {
            return Ok(SecretsOfRemovedServer::Kept(names));
        }
        for name in &names {
            self.remove(server_name, name).await?;
        }
        Ok(SecretsOfRemovedServer::Removed(names))
    }

    pub async fn names(&self, server_name: &str) -> Result<Vec<String>, McpError> {
        self.credentials
            .auth_methods(&secret_owner(server_name))
            .await
            .map_err(store_failure)
    }

    async fn read(&self, owner: &str, secret_name: &str) -> Option<String> {
        match self.credentials.get(owner, secret_name).await {
            Ok(Some(Credential::ApiKey { api_key })) => Some(api_key.expose().to_owned()),
            _ => None,
        }
    }

    async fn resolve(&self, server_name: &str, secret_name: &str) -> Result<String, McpError> {
        if let Some(value) = self.read(&secret_owner(server_name), secret_name).await {
            return Ok(value);
        }
        if let Some(value) = self.read(EXTENSION_SECRET_OWNER, secret_name).await {
            return Ok(value);
        }
        let variable = secret_variable(server_name, secret_name);
        non_empty_variable(&variable).ok_or_else(|| McpError::SecretNotConfigured {
            server: server_name.to_owned(),
            secret: secret_name.to_owned(),
            env: variable,
        })
    }
}

#[derive(Default)]
pub(super) struct ResolvedHeader {
    pub(super) value: String,
    pub(super) secrets: Vec<String>,
}

#[derive(Clone, Copy)]
enum Placeholder {
    Secret,
    Variable,
}

impl Placeholder {
    fn opening(self) -> &'static str {
        match self {
            Self::Secret => SECRET_OPENING,
            Self::Variable => VARIABLE_OPENING,
        }
    }

    fn closing(self) -> &'static str {
        match self {
            Self::Secret => SECRET_CLOSING,
            Self::Variable => VARIABLE_CLOSING,
        }
    }
}

impl McpServerSecrets {
    pub(super) async fn resolve_header(
        &self,
        server_name: &str,
        template: &str,
    ) -> Result<ResolvedHeader, McpError> {
        let mut resolved = ResolvedHeader::default();
        let mut remaining = template;
        while let Some((before, placeholder, after)) = split_at_placeholder(remaining) {
            let (name, tail) = after
                .split_once(placeholder.closing())
                .ok_or(McpError::SecretUnclosed)?;
            let name = name.trim();
            let value = match placeholder {
                Placeholder::Secret => self.resolve(server_name, name).await?,
                Placeholder::Variable => {
                    non_empty_variable(name).ok_or_else(|| McpError::SecretInvalidEnv {
                        env: name.to_owned(),
                    })?
                }
            };
            resolved.value.push_str(before);
            resolved.value.push_str(&value);
            resolved.secrets.push(value);
            remaining = tail;
        }
        resolved.value.push_str(remaining);
        Ok(resolved)
    }
}

impl McpServerConfig {
    pub fn uses_secret(&self, secret_name: &str) -> bool {
        self.headers
            .values()
            .any(|template| header_uses_secret(template, secret_name))
    }
}

fn header_uses_secret(template: &str, secret_name: &str) -> bool {
    template
        .split(SECRET_OPENING)
        .skip(1)
        .filter_map(|text| text.split_once(SECRET_CLOSING))
        .any(|(name, _)| name.trim() == secret_name)
}

fn split_at_placeholder(text: &str) -> Option<(&str, Placeholder, &str)> {
    [Placeholder::Secret, Placeholder::Variable]
        .into_iter()
        .filter_map(|placeholder| {
            text.split_once(placeholder.opening())
                .map(|(before, after)| (before, placeholder, after))
        })
        .min_by_key(|(before, _, _)| before.len())
}

fn secret_owner(server_name: &str) -> String {
    format!("mcp:{server_name}")
}

fn secret_variable(server_name: &str, secret_name: &str) -> String {
    let variable_part = |text: &str| text.to_ascii_uppercase().replace('-', "_");
    format!(
        "LH_SECRET_MCP_{}_{}",
        variable_part(server_name),
        variable_part(secret_name)
    )
}

fn non_empty_variable(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

fn store_failure(error: impl std::fmt::Display) -> McpError {
    McpError::SecretStore {
        detail: error.to_string(),
    }
}
