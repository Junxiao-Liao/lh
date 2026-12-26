use std::sync::Arc;

use rust_i18n::t;

use crate::store::DatabaseError;

use super::strings::{
    APPROVAL_DENIED, CALL_OUTCOME_UNKNOWN, CONNECT_FAILED, CONNECTION_LOST, EGRESS_DENIED,
    INTERRUPTED, INVALID_FIELD, INVALID_JSON, INVALID_SERVER_NAME, INVALID_TRANSPORT, INVALID_URL,
    JSON_PARSE_ERROR, LUA_BUDGET, LUA_CALL_LIMIT, LUA_CANCELLED, LUA_INVALID_ARGS, LUA_MEMORY,
    LUA_RUNTIME, MISSING_COMMAND, MISSING_RESULT, NO_SERVER_AVAILABLE, PAGINATION_LIMIT,
    PROTOCOL_ERROR, RESPONSE_TOO_LARGE, SCHEMA_MISMATCH, SECRET_INVALID_ENV, SECRET_NOT_CONFIGURED,
    SECRET_STORE, SECRET_UNCLOSED, SERVER_NOT_FOUND, SESSION_REJECTED, STILL_STARTING, TIMEOUT,
    TOOL_NOT_FOUND, TRUST_REQUIRED, WAITING_TO_RETRY,
};
use super::types::{UnavailableServer, list_unavailable_servers};

#[derive(Clone, Debug)]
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
    NoServerAvailable {
        servers: Vec<UnavailableServer>,
    },
    Protocol {
        name: String,
        detail: String,
    },
    ConnectionLost {
        name: String,
        reason: String,
        request_sent: bool,
    },
    SessionRejected {
        name: String,
        status: u16,
        body: String,
    },
    CallOutcomeUnknown {
        server: String,
        tool: String,
        reason: String,
    },
    WaitingToRetry {
        reason: String,
        seconds: u64,
    },
    Timeout {
        name: String,
        seconds: u64,
    },
    StillStarting {
        name: String,
    },
    Interrupted,
    Database(Arc<DatabaseError>),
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
    SecretStore {
        detail: String,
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
        Self::Database(Arc::new(source))
    }
}

impl McpError {
    pub(super) fn is_server_failure(&self) -> bool {
        matches!(
            self,
            Self::ConnectFailed { .. }
                | Self::Protocol { .. }
                | Self::ConnectionLost { .. }
                | Self::SessionRejected { .. }
                | Self::Timeout { .. }
                | Self::ResponseTooLarge { .. }
                | Self::JsonParse { .. }
                | Self::MissingResult { .. }
                | Self::PaginationLimit { .. }
        )
    }

    pub(super) fn may_have_changed_something(&self) -> bool {
        matches!(self, Self::CallOutcomeUnknown { .. } | Self::Timeout { .. })
    }

    fn format_definition_or_permission(&self) -> Option<String> {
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
            Self::Database(source) => source.to_string(),
            _ => return None,
        };
        Some(text)
    }

    fn format_connection(&self) -> Option<String> {
        let text = match self {
            Self::ConnectFailed { name, detail } => t!(
                CONNECT_FAILED,
                name = name.as_str(),
                detail = detail.as_str()
            )
            .to_string(),
            Self::NoServerAvailable { servers } => t!(
                NO_SERVER_AVAILABLE,
                servers = list_unavailable_servers(servers)
            )
            .to_string(),
            Self::Protocol { name, detail } => t!(
                PROTOCOL_ERROR,
                name = name.as_str(),
                detail = detail.as_str()
            )
            .to_string(),
            Self::ConnectionLost { name, reason, .. } => t!(
                CONNECTION_LOST,
                name = name.as_str(),
                reason = reason.as_str()
            )
            .to_string(),
            Self::SessionRejected { name, status, body } => t!(
                SESSION_REJECTED,
                name = name.as_str(),
                status = status.to_string(),
                body = body.as_str()
            )
            .to_string(),
            Self::CallOutcomeUnknown {
                server,
                tool,
                reason,
            } => t!(
                CALL_OUTCOME_UNKNOWN,
                server = server.as_str(),
                tool = tool.as_str(),
                reason = reason.as_str()
            )
            .to_string(),
            Self::WaitingToRetry { reason, seconds } => t!(
                WAITING_TO_RETRY,
                reason = reason.as_str(),
                seconds = seconds.to_string()
            )
            .to_string(),
            Self::Timeout { name, seconds } => {
                t!(TIMEOUT, name = name.as_str(), seconds = seconds.to_string()).to_string()
            }
            Self::StillStarting { name } => t!(STILL_STARTING, name = name.as_str()).to_string(),
            Self::Interrupted => t!(INTERRUPTED).to_string(),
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
            Self::SecretStore { detail } => t!(SECRET_STORE, detail = detail.as_str()).to_string(),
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
            .format_definition_or_permission()
            .or_else(|| self.format_connection())
            .unwrap_or_else(|| self.format_data_or_lua());
        formatter.write_str(&text)
    }
}

impl std::error::Error for McpError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(source) => Some(source.as_ref()),
            _ => None,
        }
    }
}
