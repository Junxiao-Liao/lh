use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use rust_i18n::t;
use serde_json::{Value as Json, json};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::{
    entry_tree::EntryOrdinal,
    extensions::{TrustDecider, manifest::TrustStore},
    provider::CredentialStore,
    store::TimestampMs,
    tools::{Action, Approver, Decision, McpToolCallAction},
};

use super::{
    catalog::{McpCatalogCache, search_catalog},
    http::HttpMcpTransport,
    protocol::{
        McpTransport, call_remote_tool, initialize_session, list_all_tools, validate_tool_arguments,
    },
    stdio::StdioMcpTransport,
    strings::{TRUST_SUMMARY, UNAVAILABLE, UNKNOWN_ACTION},
    types::{
        DEFAULT_IDLE_TIMEOUT_SECS, McpError, McpServerConfig, McpServerSummary, McpToolCallResult,
        McpToolDescriptor, McpTransportKind,
    },
};

struct ActiveConnection {
    config_hash: String,
    transport: Arc<dyn McpTransport>,
    tools: Vec<McpToolDescriptor>,
    idle_timeout: Duration,
    last_used: Instant,
}

pub struct McpCallContext<'a> {
    pub approver: Approver<'a>,
    pub trust: &'a dyn TrustDecider,
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
    pub cancel: &'a CancellationToken,
    pub idle_timeout_override: Option<Duration>,
}

pub struct McpClientManager {
    workspace_root: PathBuf,
    servers: super::store::McpServerStore,
    catalog_cache: McpCatalogCache,
    credentials: CredentialStore,
    trust_store: TrustStore,
    connections: Mutex<HashMap<String, ActiveConnection>>,
}

impl McpClientManager {
    pub fn new(
        workspace_root: PathBuf,
        home: PathBuf,
        servers: super::store::McpServerStore,
        credentials: CredentialStore,
        trust_store: TrustStore,
    ) -> Self {
        Self {
            workspace_root,
            servers,
            catalog_cache: McpCatalogCache::for_home(&home),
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
        tools.sort_by(|left, right| left.server.cmp(&right.server).then(left.tool.cmp(&right.tool)));
        (summaries, tools)
    }

    pub async fn search_tools(
        &self,
        query: &str,
        server_filter: Option<&str>,
        exact_tool: Option<&str>,
        exact_names: &[String],
        limit: usize,
        refresh: bool,
        context: &McpCallContext<'_>,
    ) -> Result<Vec<McpToolDescriptor>, McpError> {
        self.evict_idle().await;
        let enabled = self.servers.list_enabled().await?;
        let mut all_tools = Vec::new();
        for server in enabled {
            if let Some(filter) = server_filter
                && !server.name.eq_ignore_ascii_case(filter)
            {
                continue;
            }
            let hash = server.trust_hash();
            let cached = if refresh {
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
            query,
            server_filter,
            exact_tool,
            exact_names,
            limit,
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
        let (transport, descriptor) = self.connect_and_find_tool(&server, tool_name, context).await?;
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
                let (reconnected, _) = self.connect_and_find_tool(&server, tool_name, context).await?;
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
                let names: Vec<String> = obj
                    .get("names")
                    .and_then(Json::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Json::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let limit = obj
                    .get("limit")
                    .and_then(Json::as_u64)
                    .map(|n| n as usize)
                    .unwrap_or(super::catalog::DEFAULT_SEARCH_LIMIT);
                let refresh = obj.get("refresh").and_then(Json::as_bool).unwrap_or(false);
                let tools = self
                    .search_tools(query, server, tool, &names, limit, refresh, context)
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
                let arguments = obj
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let result = self
                    .call_tool(server, tool, arguments, context)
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
                let output = super::sandbox_lua::run_mcp_lua(
                    self,
                    script,
                    timeout_ms,
                    max_sub_calls,
                    context,
                )
                .await
                .map_err(|error| error.to_string())?;
                Ok(Json::String(output))
            }
            other => Err(t!(UNKNOWN_ACTION, action = other).to_string()),
        }
    }

    pub async fn evict_idle(&self) {
        let now = Instant::now();
        let evicted: Vec<Arc<dyn McpTransport>> = {
            let mut active = self.connections.lock().await;
            let stale_keys: Vec<String> = active
                .iter()
                .filter(|(_, conn)| {
                    !conn.transport.is_alive()
                        || now.saturating_duration_since(conn.last_used) >= conn.idle_timeout
                })
                .map(|(name, _)| name.clone())
                .collect();
            let mut removed = Vec::with_capacity(stale_keys.len());
            for key in stale_keys {
                if let Some(conn) = active.remove(&key) {
                    removed.push(conn.transport);
                }
            }
            removed
        };
        for transport in evicted {
            transport.close().await;
        }
    }

    pub async fn close_all(&self) {
        let drained: Vec<Arc<dyn McpTransport>> = {
            let mut active = self.connections.lock().await;
            active
                .drain()
                .map(|(_, conn)| conn.transport)
                .collect()
        };
        for transport in drained {
            transport.close().await;
        }
    }

    async fn drop_connection(&self, server_name: &str) {
        let removed = self.connections.lock().await.remove(server_name);
        if let Some(conn) = removed {
            conn.transport.close().await;
        }
    }

    async fn touch_connection(&self, server_name: &str) {
        if let Some(conn) = self.connections.lock().await.get_mut(server_name) {
            conn.last_used = Instant::now();
        }
    }

    async fn ensure_connected_and_tools(
        &self,
        server: &McpServerConfig,
        context: &McpCallContext<'_>,
    ) -> Result<Vec<McpToolDescriptor>, McpError> {
        let (_, tools) = self.ensure_connection(server, context).await?;
        Ok(tools)
    }

    async fn connect_and_find_tool(
        &self,
        server: &McpServerConfig,
        tool_name: &str,
        context: &McpCallContext<'_>,
    ) -> Result<(Arc<dyn McpTransport>, McpToolDescriptor), McpError> {
        let (transport, tools) = self.ensure_connection(server, context).await?;
        let descriptor = tools
            .into_iter()
            .find(|tool| tool.tool == tool_name)
            .ok_or_else(|| McpError::ToolNotFound {
                server: server.name.clone(),
                tool: tool_name.to_owned(),
            })?;
        Ok((transport, descriptor))
    }

    async fn ensure_connection(
        &self,
        server: &McpServerConfig,
        context: &McpCallContext<'_>,
    ) -> Result<(Arc<dyn McpTransport>, Vec<McpToolDescriptor>), McpError> {
        server.validate()?;
        let hash = server.trust_hash();
        let existing_stale = {
            let mut active = self.connections.lock().await;
            if let Some(conn) = active.get_mut(&server.name) {
                if conn.config_hash == hash && conn.transport.is_alive() {
                    conn.last_used = Instant::now();
                    return Ok((Arc::clone(&conn.transport), conn.tools.clone()));
                }
                active.remove(&server.name).map(|stale| stale.transport)
            } else {
                None
            }
        };
        if let Some(stale) = existing_stale {
            stale.close().await;
        }
        if server.scope == crate::configuration::WriteScope::Project
            && server.transport == McpTransportKind::Stdio
        {
            let trust_key = server.trust_key();
            let trusted = self
                .trust_store
                .is_trusted(&trust_key, &hash)
                .await
                .unwrap_or(false);
            if !trusted {
                let command = server.command.as_deref().unwrap_or("");
                let summary = t!(
                    TRUST_SUMMARY,
                    name = server.name.as_str(),
                    command = command
                )
                .to_string();
                if !context.trust.decide(&server.name, &summary).await {
                    return Err(McpError::TrustRequired {
                        name: server.name.clone(),
                    });
                }
                let _ = self.trust_store.trust(&trust_key, &hash, context.now).await;
            }
        }
        let transport: Arc<dyn McpTransport> = match server.transport {
            McpTransportKind::Stdio => {
                Arc::new(StdioMcpTransport::connect(server, &self.workspace_root)?)
            }
            McpTransportKind::Http => Arc::new(
                HttpMcpTransport::connect(
                    server,
                    &self.credentials,
                    Some(context.approver),
                    context.call_entry,
                    context.now,
                    context.cancel,
                )
                .await?,
            ),
        };
        if let Err(error) = initialize_session(transport.as_ref(), context.cancel).await {
            transport.close().await;
            return Err(error);
        }
        let tools = match list_all_tools(&server.name, transport.as_ref(), context.cancel).await {
            Ok(tools) => tools,
            Err(error) => {
                transport.close().await;
                return Err(error);
            }
        };
        self.catalog_cache
            .save(&server.name, &hash, &tools, context.now);
        let idle_timeout = context
            .idle_timeout_override
            .unwrap_or_else(|| Duration::from_secs(server.idle_timeout_secs));
        let mut active = self.connections.lock().await;
        active.insert(
            server.name.clone(),
            ActiveConnection {
                config_hash: hash,
                transport: Arc::clone(&transport),
                tools: tools.clone(),
                idle_timeout,
                last_used: Instant::now(),
            },
        );
        Ok((transport, tools))
    }
}
