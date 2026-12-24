mod connection;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use rust_i18n::t;
use serde_json::{Value as Json, json};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::{
    entry_tree::EntryOrdinal,
    extension_trust::{TrustDecider, TrustStore},
    mcp::{
        catalog::{McpCatalogCache, search_catalog},
        protocol::{McpTransport, call_remote_tool, validate_tool_arguments},
        strings::{UNAVAILABLE, UNKNOWN_ACTION},
        types::{
            DEFAULT_IDLE_TIMEOUT_SECS, McpError, McpServerConfig, McpServerSummary,
            McpToolCallResult, McpToolDescriptor, McpTransportKind,
        },
    },
    provider::CredentialStore,
    store::TimestampMs,
    tools::{Action, Approver, Decision, McpToolCallAction},
};

pub(super) struct ActiveConnection {
    pub(super) config_hash: String,
    pub(super) transport: Arc<dyn McpTransport>,
    pub(super) tools: Vec<McpToolDescriptor>,
    pub(super) idle_timeout: Duration,
    pub(super) last_used: Instant,
}

pub struct McpCallContext<'a> {
    pub approver: Approver<'a>,
    pub trust: &'a dyn TrustDecider,
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
    pub cancel: &'a CancellationToken,
    pub idle_timeout_override: Option<Duration>,
}

pub(super) struct McpToolSearch<'a> {
    pub(super) query: &'a str,
    pub(super) server_filter: Option<&'a str>,
    pub(super) exact_tool: Option<&'a str>,
    pub(super) exact_names: &'a [String],
    pub(super) limit: usize,
    pub(super) refresh: bool,
}

pub struct McpClientManager {
    pub(super) workspace_root: PathBuf,
    pub(super) servers: super::store::McpServerStore,
    pub(super) catalog_cache: McpCatalogCache,
    pub(super) credentials: CredentialStore,
    pub(super) trust_store: TrustStore,
    pub(super) connections: Mutex<HashMap<String, ActiveConnection>>,
}

impl McpClientManager {
    pub fn new(
        workspace_root: PathBuf,
        home: impl AsRef<Path>,
        servers: super::store::McpServerStore,
        credentials: CredentialStore,
        trust_store: TrustStore,
    ) -> Self {
        Self {
            workspace_root,
            servers,
            catalog_cache: McpCatalogCache::for_home(home.as_ref()),
            credentials,
            trust_store,
            connections: Mutex::new(HashMap::new()),
        }
    }

    pub fn store(&self) -> &super::store::McpServerStore {
        &self.servers
    }

    pub async fn has_enabled_servers(&self) -> bool {
        self.servers.has_enabled_servers().await.unwrap_or(false)
    }

    pub async fn list_enabled_servers(&self) -> Result<Vec<McpServerConfig>, McpError> {
        self.servers.list_enabled().await
    }

    pub async fn server_summaries(&self) -> Result<Vec<McpServerSummary>, McpError> {
        let enabled = self.servers.list_enabled().await?;
        let active = self.connections.lock().await;
        let mut summaries = Vec::with_capacity(enabled.len());
        for server in enabled {
            let hash = server.trust_hash();
            if let Some(conn) = active.get(&server.name)
                && conn.config_hash == hash
            {
                summaries.push(McpServerSummary {
                    name: server.name.clone(),
                    transport: server.transport.as_str().to_owned(),
                    tool_count: conn.tools.len(),
                    indexed: true,
                    summary: server.summary(),
                });
                continue;
            }
            if let Some(cached) = self.catalog_cache.load_any(&server.name, &hash) {
                summaries.push(McpServerSummary {
                    name: server.name.clone(),
                    transport: server.transport.as_str().to_owned(),
                    tool_count: cached.tools.len(),
                    indexed: true,
                    summary: server.summary(),
                });
            } else {
                summaries.push(McpServerSummary {
                    name: server.name.clone(),
                    transport: server.transport.as_str().to_owned(),
                    tool_count: 0,
                    indexed: false,
                    summary: server.summary(),
                });
            }
        }
        Ok(summaries)
    }

    pub async fn cached_catalog(&self) -> (Vec<McpServerSummary>, Vec<McpToolDescriptor>) {
        let Ok(enabled) = self.servers.list_enabled().await else {
            return (Vec::new(), Vec::new());
        };
        if enabled.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let active = self.connections.lock().await;
        let mut summaries = Vec::with_capacity(enabled.len());
        let mut tools = Vec::new();
        for server in enabled {
            let hash = server.trust_hash();
            if let Some(conn) = active.get(&server.name)
                && conn.config_hash == hash
            {
                summaries.push(McpServerSummary {
                    name: server.name.clone(),
                    transport: server.transport.as_str().to_owned(),
                    tool_count: conn.tools.len(),
                    indexed: true,
                    summary: server.summary(),
                });
                tools.extend(conn.tools.iter().cloned());
                continue;
            }
            if let Some(cached) = self.catalog_cache.load_any(&server.name, &hash) {
                summaries.push(McpServerSummary {
                    name: server.name.clone(),
                    transport: server.transport.as_str().to_owned(),
                    tool_count: cached.tools.len(),
                    indexed: true,
                    summary: server.summary(),
                });
                tools.extend(cached.tools);
            } else {
                summaries.push(McpServerSummary {
                    name: server.name.clone(),
                    transport: server.transport.as_str().to_owned(),
                    tool_count: 0,
                    indexed: false,
                    summary: server.summary(),
                });
            }
        }
        summaries.sort_by(|left, right| left.name.cmp(&right.name));
        tools.sort_by(|left, right| {
            left.server
                .cmp(&right.server)
                .then(left.tool.cmp(&right.tool))
        });
        (summaries, tools)
    }

    pub(super) async fn search_tools(
        &self,
        search: &McpToolSearch<'_>,
        context: &McpCallContext<'_>,
    ) -> Result<Vec<McpToolDescriptor>, McpError> {
        self.evict_idle().await;
        let enabled = self.servers.list_enabled().await?;
        let mut all_tools = Vec::new();
        for server in enabled {
            if let Some(filter) = search.server_filter
                && !server.name.eq_ignore_ascii_case(filter)
            {
                continue;
            }
            let hash = server.trust_hash();
            let cached = if search.refresh {
                None
            } else {
                self.catalog_cache.load(&server.name, &hash, context.now)
            };
            if let Some(cached) = cached {
                all_tools.extend(cached.tools);
                continue;
            }
            let tools = self.ensure_connected_and_tools(&server, context).await?;
            all_tools.extend(tools);
        }
        Ok(search_catalog(
            &all_tools,
            search.query,
            search.server_filter,
            search.exact_tool,
            search.exact_names,
            search.limit,
        ))
    }

    pub async fn call_tool(
        &self,
        server_name: &str,
        tool_name: &str,
        arguments: Json,
        context: &McpCallContext<'_>,
    ) -> Result<McpToolCallResult, McpError> {
        self.evict_idle().await;
        let server = self
            .servers
            .get(server_name)
            .await?
            .filter(|server| server.enabled)
            .ok_or_else(|| McpError::ServerNotFound {
                name: server_name.to_owned(),
            })?;
        let (transport, descriptor) = self
            .connect_and_find_tool(&server, tool_name, context)
            .await?;
        validate_tool_arguments(server_name, tool_name, &descriptor.input_schema, &arguments)?;
        let action = Action::McpToolCall(McpToolCallAction {
            server: server_name.to_owned(),
            tool: tool_name.to_owned(),
            read_only_hint: descriptor.read_only_hint,
        });
        let decision = tokio::select! {
            biased;
            _ = context.cancel.cancelled() => return Err(McpError::Interrupted),
            decision = context.approver.authorize(&action, context.call_entry, context.now, context.cancel) => decision,
        };
        if let Decision::Denied { reason } = decision {
            return Err(McpError::ApprovalDenied { reason });
        }
        let timeout = Duration::from_secs(
            server
                .idle_timeout_secs
                .clamp(10, DEFAULT_IDLE_TIMEOUT_SECS)
                .max(30),
        );
        match call_remote_tool(
            transport.as_ref(),
            tool_name,
            arguments.clone(),
            timeout,
            context.cancel,
        )
        .await
        {
            Ok(outcome) => {
                self.touch_connection(&server.name).await;
                Ok(outcome)
            }
            Err(McpError::TransportClosed { .. })
                if server.transport == McpTransportKind::Stdio =>
            {
                self.drop_connection(&server.name).await;
                let (reconnected, _) = self
                    .connect_and_find_tool(&server, tool_name, context)
                    .await?;
                let outcome = call_remote_tool(
                    reconnected.as_ref(),
                    tool_name,
                    arguments,
                    timeout,
                    context.cancel,
                )
                .await?;
                self.touch_connection(&server.name).await;
                Ok(outcome)
            }
            Err(error) => Err(error),
        }
    }

    pub async fn dispatch_primitive(
        &self,
        spec: &Json,
        max_sub_calls: usize,
        context: &McpCallContext<'_>,
    ) -> Result<Json, String> {
        let Some(obj) = spec.as_object() else {
            return Err(t!(UNKNOWN_ACTION, action = "<non-object>").to_string());
        };
        let action = obj
            .get("action")
            .and_then(Json::as_str)
            .unwrap_or("")
            .trim();
        match action {
            "servers" => {
                let summaries = self
                    .server_summaries()
                    .await
                    .map_err(|error| error.to_string())?;
                serde_json::to_value(summaries).map_err(|error| error.to_string())
            }
            "search" => {
                let query = obj.get("query").and_then(Json::as_str).unwrap_or("");
                let server = obj.get("server").and_then(Json::as_str);
                let tool = obj.get("tool").and_then(Json::as_str);
                let names: Vec<String> =
                    obj.get("names")
                        .and_then(Json::as_array)
                        .map_or_default(|items| {
                            items
                                .iter()
                                .filter_map(Json::as_str)
                                .map(str::to_owned)
                                .collect()
                        });
                let limit = obj
                    .get("limit")
                    .and_then(Json::as_u64)
                    .map_or(super::catalog::DEFAULT_SEARCH_LIMIT, |n| n as usize);
                let refresh = obj.get("refresh").and_then(Json::as_bool).unwrap_or(false);
                let tools = Box::pin(self.search_tools(
                    &McpToolSearch {
                        query,
                        server_filter: server,
                        exact_tool: tool,
                        exact_names: &names,
                        limit,
                        refresh,
                    },
                    context,
                ))
                .await
                .map_err(|error| error.to_string())?;
                serde_json::to_value(tools).map_err(|error| error.to_string())
            }
            "call" => {
                let server = obj
                    .get("server")
                    .and_then(Json::as_str)
                    .ok_or_else(|| t!(UNAVAILABLE).to_string())?;
                let tool = obj
                    .get("tool")
                    .and_then(Json::as_str)
                    .ok_or_else(|| t!(UNAVAILABLE).to_string())?;
                let arguments = obj.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let result = Box::pin(self.call_tool(server, tool, arguments, context))
                    .await
                    .map_err(|error| error.to_string())?;
                Ok(json!({
                    "text": result.text,
                    "content": result.content,
                    "is_error": result.is_error,
                }))
            }
            "run" => {
                let script = obj
                    .get("script")
                    .and_then(Json::as_str)
                    .ok_or_else(|| t!(UNKNOWN_ACTION, action = "run").to_string())?;
                let timeout_ms = obj
                    .get("timeout_ms")
                    .and_then(Json::as_u64)
                    .unwrap_or(super::sandbox_lua::DEFAULT_TIMEOUT_MS);
                let output = Box::pin(super::sandbox_lua::run_mcp_lua(
                    self,
                    script,
                    timeout_ms,
                    max_sub_calls,
                    context,
                ))
                .await
                .map_err(|error| error.to_string())?;
                Ok(Json::String(output))
            }
            other => Err(t!(UNKNOWN_ACTION, action = other).to_string()),
        }
    }
}
