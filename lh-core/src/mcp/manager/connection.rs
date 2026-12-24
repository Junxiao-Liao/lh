use std::{sync::Arc, time::Duration};

use rust_i18n::t;

use crate::mcp::{
    http::HttpMcpTransport,
    protocol::{McpTransport, initialize_session, list_all_tools},
    stdio::StdioMcpTransport,
    strings::TRUST_SUMMARY,
    types::{McpError, McpServerConfig, McpToolDescriptor, McpTransportKind},
};

use super::{McpCallContext, McpClientManager, connection_pool::ConnectedServer};

impl McpClientManager {
    pub async fn close_all(&self) {
        self.connections.close_all().await;
    }

    pub(super) async fn ensure_connected_and_tools(
        &self,
        server: &McpServerConfig,
        context: &McpCallContext<'_>,
    ) -> Result<Vec<McpToolDescriptor>, McpError> {
        Ok(self.ensure_connection(server, context).await?.tools)
    }

    pub(super) async fn connect_and_find_tool(
        &self,
        server: &McpServerConfig,
        tool_name: &str,
        context: &McpCallContext<'_>,
    ) -> Result<(Arc<dyn McpTransport>, McpToolDescriptor), McpError> {
        let connected = self.ensure_connection(server, context).await?;
        let descriptor = connected
            .tools
            .into_iter()
            .find(|tool| tool.tool == tool_name)
            .ok_or_else(|| McpError::ToolNotFound {
                server: server.name.clone(),
                tool: tool_name.to_owned(),
            })?;
        Ok((connected.transport, descriptor))
    }

    pub(super) async fn ensure_connection(
        &self,
        server: &McpServerConfig,
        context: &McpCallContext<'_>,
    ) -> Result<ConnectedServer, McpError> {
        server.validate()?;
        let hash = server.trust_hash();
        let idle_timeout = context
            .idle_timeout_override
            .unwrap_or_else(|| Duration::from_secs(server.idle_timeout_secs));
        if let Some(connected) = self
            .connections
            .reuse(&server.name, &hash, idle_timeout)
            .await
        {
            return Ok(connected);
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
        let connected = ConnectedServer { transport, tools };
        self.connections
            .insert(&server.name, hash, connected.clone(), idle_timeout)
            .await;
        Ok(connected)
    }
}
