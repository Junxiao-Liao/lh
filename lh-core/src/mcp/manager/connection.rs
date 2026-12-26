use std::{
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use rust_i18n::t;

use crate::{
    configuration::WriteScope,
    mcp::{
        error::McpError,
        protocol::list_all_tools,
        strings::{TRUST_DIRECTORY, TRUST_ENVIRONMENT, TRUST_SUMMARY},
        types::{McpServerConfig, McpTransportKind},
    },
    tools::{Action, Decision, EgressAction, ExecutionLocation, program_command_line},
};

use super::{
    McpCallContext, McpClientManager, connection_pool::ConnectedServer,
    failed_connections::RetryPause, server_starts::ServerStart,
};

impl McpClientManager {
    pub async fn close_all(&self) {
        self.starts.stop_all().await;
        self.connector.connections.close_all().await;
        self.connector.failed_connections.forget_all().await;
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
        self.open_connection(server, None, context).await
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
        self.open_connection(server, None, context).await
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
        self.connector
            .failed_connections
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
            .connector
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
        patience: Option<Duration>,
        context: &McpCallContext<'_>,
    ) -> Result<ConnectedServer, McpError> {
        let start = self.starts.begin_or_join(
            &self.connector,
            ServerStart {
                server: server.clone(),
                idle_timeout: server.idle_timeout(context.default_idle_timeout),
                now: context.now,
            },
        );
        tokio::select! {
            biased;
            () = context.cancel.cancelled() => {
                self.starts.stop(&server.name);
                Err(McpError::Interrupted)
            }
            connected = start.wait(&server.name, patience) => connected,
        }
    }

    pub(super) async fn list_tools_again(
        &self,
        server: &McpServerConfig,
        connected: ConnectedServer,
        patience: Option<Duration>,
        context: &McpCallContext<'_>,
    ) -> Result<ConnectedServer, McpError> {
        let transport = Arc::clone(&connected.transport);
        let timeout = patience.or_else(|| server.first_contact_limit());
        transport.tools_changed().store(false, Ordering::Release);
        let connector = &self.connector;
        match list_all_tools(&server.name, transport.as_ref(), timeout, context.cancel).await {
            Ok(list) => {
                connector.catalog_cache.save(
                    &server.name,
                    &server.config_hash(),
                    &list,
                    context.now,
                );
                connector
                    .connections
                    .replace_tools(&server.name, &connected, &list)
                    .await;
                Ok(ConnectedServer { transport, list })
            }
            Err(McpError::ConnectionLost { .. } | McpError::SessionRejected { .. }) => {
                connector
                    .connections
                    .discard(&server.name, &connected)
                    .await;
                drop((transport, connected));
                self.open_connection(server, patience, context).await
            }
            Err(error) => {
                transport.tools_changed().store(true, Ordering::Release);
                Err(error)
            }
        }
    }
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
