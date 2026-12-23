use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use rust_i18n::t;
use tokio_util::sync::CancellationToken;

use crate::{
    mcp::{
        http::HttpMcpTransport,
        protocol::{McpTransport, initialize_session, list_all_tools},
        stdio::StdioMcpTransport,
        strings::UNAVAILABLE,
        types::{
            McpError, McpServerConfig, McpToolDescriptor, McpTransportKind,
        },
    },
};

use super::{ActiveConnection, McpClientManager};

impl McpClientManager {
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

    pub(super) async fn drop_connection(&self, server_name: &str) {
        let removed = self.connections.lock().await.remove(server_name);
        if let Some(conn) = removed {
            conn.transport.close().await;
        }
    }

    pub(super) async fn touch_connection(&self, server_name: &str) {
        if let Some(conn) = self.connections.lock().await.get_mut(server_name) {
            conn.last_used = Instant::now();
        }
    }

    pub(super) async fn ensure_connected_and_tools(
        &self,
        server: &McpServerConfig,
        context: &McpCallContext<'_>,
    ) -> Result<Vec<McpToolDescriptor>, McpError> {
        let (_, tools) = self.ensure_connection(server, context).await?;
        Ok(tools)
    }

    pub(super) async fn connect_and_find_tool(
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

    pub(super) async fn ensure_connection(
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
