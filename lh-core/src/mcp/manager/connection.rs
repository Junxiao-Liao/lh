use std::sync::Arc;

use rust_i18n::t;
use tokio_util::sync::CancellationToken;

use crate::{
    configuration::WriteScope,
    mcp::{
        error::McpError,
        http::HttpMcpTransport,
        protocol::{McpTransport, initialize_session, list_all_tools},
        stdio::StdioMcpTransport,
        strings::TRUST_SUMMARY,
        types::{McpServerConfig, McpToolDescriptor, McpTransportKind},
    },
    tools::{Action, Decision, EgressAction, ExecutionLocation},
};

use super::{McpCallContext, McpClientManager, connection_pool::ConnectedServer};

impl McpClientManager {
    pub async fn close_all(&self) {
        self.connections.close_all().await;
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

    async fn ensure_connection(
        &self,
        server: &McpServerConfig,
        context: &McpCallContext<'_>,
    ) -> Result<ConnectedServer, McpError> {
        if let Some(connected) = self.reuse_connection(server, context).await? {
            return Ok(connected);
        }
        self.approve_connection(server, context).await?;
        self.open_connection(server, context).await
    }

    pub(super) async fn reuse_connection(
        &self,
        server: &McpServerConfig,
        context: &McpCallContext<'_>,
    ) -> Result<Option<ConnectedServer>, McpError> {
        server.validate()?;
        let idle_timeout = server.idle_timeout(context.default_idle_timeout);
        Ok(self
            .connections
            .reuse(&server.name, &server.config_hash(), idle_timeout)
            .await)
    }

    pub(super) async fn approve_connection(
        &self,
        server: &McpServerConfig,
        context: &McpCallContext<'_>,
    ) -> Result<(), McpError> {
        match server.transport {
            McpTransportKind::Stdio if server.scope == WriteScope::Project => {
                self.require_trusted_command(server, context).await
            }
            McpTransportKind::Stdio => Ok(()),
            McpTransportKind::Http => require_egress_approval(server, context).await,
        }
    }

    async fn require_trusted_command(
        &self,
        server: &McpServerConfig,
        context: &McpCallContext<'_>,
    ) -> Result<(), McpError> {
        let trust_key = server.trust_key();
        let trust_hash = server.trust_hash();
        let trusted = self
            .trust_store
            .is_trusted(&trust_key, &trust_hash)
            .await
            .unwrap_or(false);
        if trusted {
            return Ok(());
        }
        let summary = t!(
            TRUST_SUMMARY,
            name = server.name.as_str(),
            command = server.command.as_deref().unwrap_or("")
        );
        if !context.trust.decide(&server.name, &summary).await {
            return Err(McpError::TrustRequired {
                name: server.name.clone(),
            });
        }
        let _ = self
            .trust_store
            .trust(&trust_key, &trust_hash, context.now)
            .await;
        Ok(())
    }

    pub(super) async fn open_connection(
        &self,
        server: &McpServerConfig,
        context: &McpCallContext<'_>,
    ) -> Result<ConnectedServer, McpError> {
        let transport: Arc<dyn McpTransport> = match server.transport {
            McpTransportKind::Stdio => {
                Arc::new(StdioMcpTransport::connect(server, &self.workspace_root)?)
            }
            McpTransportKind::Http => {
                Arc::new(HttpMcpTransport::connect(server, &self.credentials).await?)
            }
        };
        let tools = match load_tools(server, transport.as_ref(), context.cancel).await {
            Ok(tools) => tools,
            Err(error) => {
                transport.close().await;
                return Err(error);
            }
        };
        let config_hash = server.config_hash();
        self.catalog_cache
            .save(&server.name, &config_hash, &tools, context.now);
        let connected = ConnectedServer { transport, tools };
        self.connections
            .insert(
                &server.name,
                config_hash,
                connected.clone(),
                server.idle_timeout(context.default_idle_timeout),
            )
            .await;
        Ok(connected)
    }
}

async fn load_tools(
    server: &McpServerConfig,
    transport: &dyn McpTransport,
    cancel: &CancellationToken,
) -> Result<Vec<McpToolDescriptor>, McpError> {
    initialize_session(transport, cancel).await?;
    list_all_tools(&server.name, transport, cancel).await
}

async fn require_egress_approval(
    server: &McpServerConfig,
    context: &McpCallContext<'_>,
) -> Result<(), McpError> {
    let host = server.remote_host()?;
    let url = server.url.as_deref().unwrap_or_default();
    let action = Action::Egress(EgressAction {
        host: host.clone(),
        command: Some(format!("MCP HTTP {url}")),
        location: ExecutionLocation::Host,
    });
    let decision = tokio::select! {
        biased;
        _ = context.cancel.cancelled() => return Err(McpError::Interrupted),
        decision = context.approver.authorize(&action, context.call_entry, context.now, context.cancel) => decision,
    };
    match decision {
        Decision::Denied { reason } => Err(McpError::EgressDenied { host, reason }),
        _ => Ok(()),
    }
}
