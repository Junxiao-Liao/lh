use std::{sync::Arc, time::Instant};

use rust_i18n::t;
use tokio_util::sync::CancellationToken;

use crate::{
    configuration::WriteScope,
    mcp::{
        error::McpError,
        http::HttpMcpTransport,
        protocol::{McpTransport, initialize_session, list_all_tools},
        stdio::StdioMcpTransport,
        strings::{TRUST_DIRECTORY, TRUST_ENVIRONMENT, TRUST_SUMMARY},
        types::{McpServerConfig, McpToolDescriptor, McpTransportKind},
    },
    tools::{Action, Decision, EgressAction, ExecutionLocation, program_command_line},
};

use super::{
    McpCallContext, McpClientManager, connection_pool::ConnectedServer,
    failed_connections::RetryPause,
};

impl McpClientManager {
    pub async fn close_all(&self) {
        self.connections.close_all().await;
        self.failed_connections.forget_all().await;
    }

    pub(super) async fn ensure_connection(
        &self,
        server: &McpServerConfig,
        context: &McpCallContext<'_>,
    ) -> Result<ConnectedServer, McpError> {
        if let Some(connected) = self.reuse_connection(server, context).await? {
            return Ok(connected);
        }
        self.wait_until_next_attempt(server, context).await?;
        self.approve_connection(server, context).await?;
        self.open_connection(server, context).await
    }

    pub(super) async fn reconnect(
        &self,
        server: &McpServerConfig,
        context: &McpCallContext<'_>,
    ) -> Result<ConnectedServer, McpError> {
        if let Some(connected) = self.reuse_connection(server, context).await? {
            return Ok(connected);
        }
        self.wait_until_next_attempt(server, context).await?;
        self.open_connection(server, context).await
    }

    pub(super) async fn wait_until_next_attempt(
        &self,
        server: &McpServerConfig,
        context: &McpCallContext<'_>,
    ) -> Result<(), McpError> {
        let Some(pause) = self.retry_pause(server).await else {
            return Ok(());
        };
        tokio::select! {
            biased;
            () = context.cancel.cancelled() => Err(McpError::Interrupted),
            () = tokio::time::sleep(pause.remaining) => Ok(()),
        }
    }

    pub(super) async fn retry_pause(&self, server: &McpServerConfig) -> Option<RetryPause> {
        self.failed_connections
            .pause(&server.name, &server.config_hash())
            .await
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
        let asked_at = Instant::now();
        let accepted = context
            .trust
            .decide(&server.name, &started_program(server))
            .await;
        context
            .approver
            .add_user_wait(context.call_entry, asked_at.elapsed());
        if !accepted {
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
        let opened = self.start_and_list_tools(server, context).await;
        if let Err(error) = &opened
            && error.is_server_failure()
        {
            self.failed_connections
                .record(&server.name, server.config_hash(), error.to_string())
                .await;
        }
        opened
    }

    pub(super) async fn list_tools_again(
        &self,
        server: &McpServerConfig,
        connected: ConnectedServer,
        context: &McpCallContext<'_>,
    ) -> Result<Vec<McpToolDescriptor>, McpError> {
        let listed =
            list_all_tools(&server.name, connected.transport.as_ref(), context.cancel).await;
        match listed {
            Ok(tools) => {
                self.catalog_cache
                    .save(&server.name, &server.config_hash(), &tools, context.now);
                self.connections
                    .replace_tools(&server.name, &connected, &tools)
                    .await;
                Ok(tools)
            }
            Err(McpError::ConnectionLost { .. } | McpError::SessionRejected { .. }) => {
                self.connections.discard(&server.name, &connected).await;
                drop(connected);
                Ok(self.open_connection(server, context).await?.tools)
            }
            Err(error) => Err(error),
        }
    }

    async fn start_and_list_tools(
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
        web_request: None,
        location: ExecutionLocation::Host,
    });
    match context.authorize(&action).await? {
        Decision::Allowed { .. } => Ok(()),
        Decision::Denied { reason } => Err(McpError::EgressDenied { host, reason }),
    }
}

fn started_program(server: &McpServerConfig) -> String {
    let command = program_command_line(server.command.as_deref().unwrap_or_default(), &server.args);
    let directory = server
        .cwd
        .as_deref()
        .map(|directory| t!(TRUST_DIRECTORY, directory = directory));
    let environment = (!server.env.is_empty()).then(|| {
        let names = server.env.keys().map(String::as_str).collect::<Vec<_>>();
        t!(TRUST_ENVIRONMENT, names = names.join(", "))
    });
    [t!(
        TRUST_SUMMARY,
        name = server.name.as_str(),
        command = command
    )]
    .into_iter()
    .chain(directory)
    .chain(environment)
    .collect::<Vec<_>>()
    .join("\n")
}
