use std::{collections::BTreeMap, time::Duration};

use rust_i18n::t;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use sha2::{Digest, Sha256};

use crate::{configuration::WriteScope, store::TimestampMs};

use super::error::McpError;

pub const INHERITED_IDLE_TIMEOUT_SECS: u64 = 0;
pub(super) const DEFAULT_MAX_SUB_CALLS: usize = 1000;
pub(super) const LONGEST_SERVER_NAME: usize = 64;
const HTTP_FIRST_CONTACT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpTransportKind {
    Stdio,
    Http,
}

impl McpTransportKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stdio => "stdio",
            Self::Http => "http",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "stdio" => Some(Self::Stdio),
            "http" | "sse" | "streamable-http" | "streamablehttp" => Some(Self::Http),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpServerConfig {
    pub name: String,
    pub transport: McpTransportKind,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub cwd: Option<String>,
    pub url: Option<String>,
    pub headers: BTreeMap<String, String>,
    pub enabled: bool,
    pub idle_timeout_secs: u64,
    pub description: Option<String>,
    pub scope: WriteScope,
    pub updated_at_ms: TimestampMs,
}

impl McpServerConfig {
    pub fn validate(&self) -> Result<(), McpError> {
        validate_server_name(&self.name)?;
        self.validate_target()
    }

    pub(super) fn validate_target(&self) -> Result<(), McpError> {
        match self.transport {
            McpTransportKind::Stdio => {
                if self
                    .command
                    .as_deref()
                    .is_none_or(|command| command.trim().is_empty())
                {
                    return Err(McpError::MissingCommand {
                        name: self.name.clone(),
                    });
                }
            }
            McpTransportKind::Http => {
                let valid = self.url.as_deref().is_some_and(is_valid_http_url);
                if !valid {
                    return Err(McpError::InvalidUrl {
                        name: self.name.clone(),
                    });
                }
            }
        }
        Ok(())
    }

    pub fn summary(&self) -> String {
        if let Some(description) = self
            .description
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            return truncate_chars(description, 80);
        }
        match self.transport {
            McpTransportKind::Stdio => self.command.as_deref().map_or_else(
                || t!(super::strings::DEFAULT_SERVER_SUMMARY).to_string(),
                |command| truncate_chars(command, 80),
            ),
            McpTransportKind::Http => self.url.as_deref().map_or_else(
                || t!(super::strings::DEFAULT_SERVER_SUMMARY).to_string(),
                |url| truncate_chars(url, 80),
            ),
        }
    }

    pub(super) fn first_contact_limit(&self) -> Option<Duration> {
        (self.transport == McpTransportKind::Http).then_some(HTTP_FIRST_CONTACT)
    }

    pub fn idle_timeout(&self, extension_default: Option<Duration>) -> Option<Duration> {
        match self.idle_timeout_secs {
            INHERITED_IDLE_TIMEOUT_SECS => extension_default,
            secs => Some(Duration::from_secs(secs)),
        }
    }

    pub(super) fn remote_host(&self) -> Result<String, McpError> {
        self.url
            .as_deref()
            .and_then(|url| url::Url::parse(url).ok())
            .and_then(|url| url.host_str().map(str::to_ascii_lowercase))
            .ok_or_else(|| McpError::InvalidUrl {
                name: self.name.clone(),
            })
    }

    pub fn trust_key(&self) -> String {
        format!("mcp:{}", self.name)
    }

    pub fn trust_hash(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.name.as_bytes());
        hasher.update(b"\0");
        hasher.update(self.transport.as_str().as_bytes());
        hasher.update(b"\0");
        if let Some(command) = &self.command {
            hasher.update(command.as_bytes());
        }
        hasher.update(b"\0");
        for arg in &self.args {
            hasher.update(arg.as_bytes());
            hasher.update(b"\0");
        }
        for (key, value) in &self.env {
            hasher.update(key.as_bytes());
            hasher.update(b"=");
            hasher.update(value.as_bytes());
            hasher.update(b"\0");
        }
        if let Some(cwd) = &self.cwd {
            hasher.update(cwd.as_bytes());
        }
        hex_digest(hasher)
    }

    pub fn config_hash(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.trust_hash().as_bytes());
        if let Some(url) = &self.url {
            hasher.update(url.as_bytes());
        }
        hasher.update(b"\0");
        for (name, template) in &self.headers {
            hasher.update(name.as_bytes());
            hasher.update(b"=");
            hasher.update(template.as_bytes());
            hasher.update(b"\0");
        }
        hex_digest(hasher)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct McpToolDescriptor {
    pub server: String,
    pub tool: String,
    pub description: String,
    pub summary: String,
    pub input_schema: Json,
    pub read_only_hint: bool,
    pub schema_hash: String,
}

impl McpToolDescriptor {
    pub fn from_raw(
        server: &str,
        tool: String,
        description: String,
        input_schema: Json,
        read_only_hint: bool,
    ) -> Self {
        let summary = summarize_one_line(&description, 80);
        let schema_hash = hash_json(&input_schema);
        Self {
            server: server.to_owned(),
            tool,
            description,
            summary,
            input_schema,
            read_only_hint,
            schema_hash,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct ToolList {
    pub(super) tools: Vec<McpToolDescriptor>,
    #[serde(default)]
    pub(super) has_no_end: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerSummary {
    pub name: String,
    pub transport: String,
    pub tool_count: usize,
    pub indexed: bool,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UnavailableServer {
    pub server: String,
    pub reason: String,
}

impl std::fmt::Display for UnavailableServer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "- {}: {}", self.server, self.reason)
    }
}

pub(super) fn list_unavailable_servers(servers: &[UnavailableServer]) -> String {
    servers
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct McpSearchResults {
    pub(super) tools: Vec<McpToolDescriptor>,
    pub(super) more_matches: Vec<String>,
    pub(super) unavailable: Vec<UnavailableServer>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct McpToolCallResult {
    pub content: Json,
    pub text: String,
    pub is_error: bool,
}

pub fn validate_server_name(name: &str) -> Result<(), McpError> {
    let valid = !name.is_empty()
        && name.len() <= LONGEST_SERVER_NAME
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        && !name.starts_with('-');
    if !valid {
        return Err(McpError::InvalidServerName {
            name: name.to_owned(),
        });
    }
    Ok(())
}

pub(super) fn is_valid_http_url(text: &str) -> bool {
    let Ok(parsed) = url::Url::parse(text.trim()) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https") && parsed.has_host()
}

pub(super) fn summarize_one_line(text: &str, max_chars: usize) -> String {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&normalized, max_chars)
}

pub(super) fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        let trimmed: String = collected
            .chars()
            .take(max_chars.saturating_sub(3))
            .collect();
        format!("{trimmed}...")
    } else {
        collected
    }
}

pub(super) fn hash_json(value: &Json) -> String {
    let serialized = serde_json::to_string(value).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(serialized.as_bytes());
    hex_digest(hasher)
}

fn hex_digest(hasher: Sha256) -> String {
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
