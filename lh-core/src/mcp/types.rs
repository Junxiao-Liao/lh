use std::{collections::BTreeMap, time::Duration};

use rust_i18n::t;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use sha2::{Digest, Sha256};

use crate::{
    configuration::WriteScope,
    store::{DatabaseError, TimestampMs},
};

use super::strings::{
    APPROVAL_DENIED, CONNECT_FAILED, EGRESS_DENIED, INTERRUPTED, INVALID_FIELD, INVALID_JSON,
    INVALID_SERVER_NAME, INVALID_TRANSPORT, INVALID_URL, JSON_PARSE_ERROR, LUA_BUDGET,
    LUA_CALL_LIMIT, LUA_CANCELLED, LUA_INVALID_ARGS, LUA_MEMORY, LUA_RUNTIME, LUA_TIMEOUT,
    MISSING_COMMAND, MISSING_RESULT, PAGINATION_LIMIT, PROTOCOL_ERROR, RESPONSE_TOO_LARGE,
    SCHEMA_MISMATCH, SECRET_INVALID_ENV, SECRET_NOT_CONFIGURED, SECRET_UNCLOSED, SERVER_NOT_FOUND,
    TIMEOUT, TOOL_NOT_FOUND, TRANSPORT_CLOSED, TRUST_REQUIRED,
};

pub const DEFAULT_IDLE_TIMEOUT_SECS: u64 = 300;
pub const INHERITED_IDLE_TIMEOUT_SECS: u64 = 0;
pub const MIN_IDLE_TIMEOUT_SECS: u64 = 10;
pub const MAX_IDLE_TIMEOUT_SECS: u64 = 3600;
pub const DEFAULT_MAX_SUB_CALLS: usize = 32;
pub const MAX_SUB_CALLS_LIMIT: usize = 128;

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
            "http" | "sse" | "streamable-http" => Some(Self::Http),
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

    pub fn idle_timeout(&self, extension_default: Duration) -> Duration {
        match self.idle_timeout_secs {
            INHERITED_IDLE_TIMEOUT_SECS => extension_default,
            secs => Duration::from_secs(bounded_idle_timeout_secs(secs)),
        }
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
        let digest = hasher.finalize();
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerSummary {
    pub name: String,
    pub transport: String,
    pub tool_count: usize,
    pub indexed: bool,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct McpToolCallResult {
    pub content: Json,
    pub text: String,
    pub is_error: bool,
}

#[derive(Debug)]
pub enum McpError {
    InvalidServerName {
        name: String,
    },
    InvalidTransport {
        transport: String,
    },
    MissingCommand {
        name: String,
    },
    InvalidUrl {
        name: String,
    },
    ServerNotFound {
        name: String,
    },
    ToolNotFound {
        server: String,
        tool: String,
    },
    SchemaMismatch {
        server: String,
        tool: String,
        error: String,
        schema: String,
    },
    TrustRequired {
        name: String,
    },
    ApprovalDenied {
        reason: String,
    },
    EgressDenied {
        host: String,
        reason: String,
    },
    ConnectFailed {
        name: String,
        detail: String,
    },
    Protocol {
        name: String,
        detail: String,
    },
    TransportClosed {
        name: String,
    },
    Timeout {
        name: String,
        seconds: u64,
    },
    Interrupted,
    Database(DatabaseError),
    InvalidJson {
        detail: String,
    },
    InvalidField {
        field: String,
        detail: String,
    },
    SecretNotConfigured {
        server: String,
        secret: String,
        env: String,
    },
    SecretUnclosed,
    SecretInvalidEnv {
        env: String,
    },
    ResponseTooLarge {
        name: String,
        limit: usize,
    },
    LuaCallLimit {
        limit: usize,
    },
    LuaMemory,
    LuaBudget,
    LuaCancelled,
    LuaTimeout {
        ms: u64,
    },
    LuaRuntime {
        detail: String,
    },
    LuaInvalidArgs {
        function: String,
        detail: String,
    },
    JsonParse {
        name: String,
        detail: String,
    },
    MissingResult {
        name: String,
    },
    PaginationLimit {
        name: String,
    },
}

impl From<DatabaseError> for McpError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl McpError {
    fn format_config_or_transport(&self) -> Option<String> {
        let text = match self {
            Self::InvalidServerName { name } => {
                t!(INVALID_SERVER_NAME, name = name.as_str()).to_string()
            }
            Self::InvalidTransport { transport } => {
                t!(INVALID_TRANSPORT, transport = transport.as_str()).to_string()
            }
            Self::MissingCommand { name } => t!(MISSING_COMMAND, name = name.as_str()).to_string(),
            Self::InvalidUrl { name } => t!(INVALID_URL, name = name.as_str()).to_string(),
            Self::ServerNotFound { name } => t!(SERVER_NOT_FOUND, name = name.as_str()).to_string(),
            Self::ToolNotFound { server, tool } => t!(
                TOOL_NOT_FOUND,
                server = server.as_str(),
                tool = tool.as_str()
            )
            .to_string(),
            Self::SchemaMismatch {
                server,
                tool,
                error,
                schema,
            } => t!(
                SCHEMA_MISMATCH,
                server = server.as_str(),
                tool = tool.as_str(),
                error = error.as_str(),
                schema = schema.as_str()
            )
            .to_string(),
            Self::TrustRequired { name } => t!(TRUST_REQUIRED, name = name.as_str()).to_string(),
            Self::ApprovalDenied { reason } => {
                t!(APPROVAL_DENIED, reason = reason.as_str()).to_string()
            }
            Self::EgressDenied { host, reason } => t!(
                EGRESS_DENIED,
                host = host.as_str(),
                reason = reason.as_str()
            )
            .to_string(),
            Self::ConnectFailed { name, detail } => t!(
                CONNECT_FAILED,
                name = name.as_str(),
                detail = detail.as_str()
            )
            .to_string(),
            Self::Protocol { name, detail } => t!(
                PROTOCOL_ERROR,
                name = name.as_str(),
                detail = detail.as_str()
            )
            .to_string(),
            Self::TransportClosed { name } => {
                t!(TRANSPORT_CLOSED, name = name.as_str()).to_string()
            }
            Self::Timeout { name, seconds } => {
                t!(TIMEOUT, name = name.as_str(), seconds = seconds.to_string()).to_string()
            }
            Self::Interrupted => t!(INTERRUPTED).to_string(),
            Self::Database(source) => source.to_string(),
            _ => return None,
        };
        Some(text)
    }

    fn format_data_or_lua(&self) -> String {
        match self {
            Self::InvalidJson { detail } => t!(INVALID_JSON, detail = detail.as_str()).to_string(),
            Self::InvalidField { field, detail } => t!(
                INVALID_FIELD,
                field = field.as_str(),
                detail = detail.as_str()
            )
            .to_string(),
            Self::SecretNotConfigured {
                server,
                secret,
                env,
            } => t!(
                SECRET_NOT_CONFIGURED,
                server = server.as_str(),
                secret = secret.as_str(),
                env = env.as_str()
            )
            .to_string(),
            Self::SecretUnclosed => t!(SECRET_UNCLOSED).to_string(),
            Self::SecretInvalidEnv { env } => {
                t!(SECRET_INVALID_ENV, env = env.as_str()).to_string()
            }
            Self::ResponseTooLarge { name, limit } => t!(
                RESPONSE_TOO_LARGE,
                name = name.as_str(),
                limit = limit.to_string()
            )
            .to_string(),
            Self::LuaCallLimit { limit } => {
                t!(LUA_CALL_LIMIT, limit = limit.to_string()).to_string()
            }
            Self::LuaMemory => t!(LUA_MEMORY).to_string(),
            Self::LuaBudget => t!(LUA_BUDGET).to_string(),
            Self::LuaCancelled => t!(LUA_CANCELLED).to_string(),
            Self::LuaTimeout { ms } => t!(LUA_TIMEOUT, ms = ms.to_string()).to_string(),
            Self::LuaRuntime { detail } => t!(LUA_RUNTIME, detail = detail.as_str()).to_string(),
            Self::LuaInvalidArgs { function, detail } => t!(
                LUA_INVALID_ARGS,
                function = function.as_str(),
                detail = detail.as_str()
            )
            .to_string(),
            Self::JsonParse { name, detail } => t!(
                JSON_PARSE_ERROR,
                name = name.as_str(),
                detail = detail.as_str()
            )
            .to_string(),
            Self::MissingResult { name } => t!(MISSING_RESULT, name = name.as_str()).to_string(),
            Self::PaginationLimit { name } => {
                t!(PAGINATION_LIMIT, name = name.as_str()).to_string()
            }
            _ => String::new(),
        }
    }
}

impl std::fmt::Display for McpError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = self
            .format_config_or_transport()
            .unwrap_or_else(|| self.format_data_or_lua());
        formatter.write_str(&text)
    }
}

impl std::error::Error for McpError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
            _ => None,
        }
    }
}

pub fn validate_server_name(name: &str) -> Result<(), McpError> {
    let valid = !name.is_empty()
        && name.len() <= 64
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

pub(super) fn bounded_idle_timeout_secs(secs: u64) -> u64 {
    match secs {
        INHERITED_IDLE_TIMEOUT_SECS => INHERITED_IDLE_TIMEOUT_SECS,
        _ => secs.clamp(MIN_IDLE_TIMEOUT_SECS, MAX_IDLE_TIMEOUT_SECS),
    }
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
    let digest = hasher.finalize();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}
