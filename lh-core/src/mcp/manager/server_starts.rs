use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, Weak},
    time::Duration,
};

use futures_util::{
    FutureExt,
    future::{BoxFuture, Shared, join_all},
};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::{
    mcp::{
        catalog::McpCatalogCache,
        error::McpError,
        http::HttpMcpTransport,
        protocol::{McpTransport, initialize_session, list_all_tools},
        stdio::StdioMcpTransport,
        types::{McpServerConfig, McpTransportKind, ToolList},
    },
    provider::CredentialStore,
    store::TimestampMs,
};

use super::{
    connection_pool::{ConnectedServer, ConnectionPool},
    failed_connections::FailedConnections,
};

type StartOutcome = Shared<BoxFuture<'static, Result<ConnectedServer, McpError>>>;

#[derive(Clone)]
pub(super) struct ServerStart {
    pub(super) server: McpServerConfig,
    pub(super) idle_timeout: Option<Duration>,
    pub(super) now: TimestampMs,
}

#[derive(Clone)]
pub(super) struct RunningStart {
    config_hash: String,
    began: Instant,
    stop: CancellationToken,
    outcome: StartOutcome,
}

impl RunningStart {
    pub(super) async fn wait(
        self,
        server_name: &str,
        patience: Option<Duration>,
    ) -> Result<ConnectedServer, McpError> {
        let limit = patience.unwrap_or(Duration::MAX);
        let remaining = limit.saturating_sub(self.began.elapsed());
        tokio::time::timeout(remaining, self.outcome)
            .await
            .unwrap_or_else(|_| {
                Err(McpError::StillStarting {
                    name: server_name.to_owned(),
                })
            })
    }
}

#[derive(Default)]
pub(super) struct ServerStarts {
    running: Mutex<HashMap<String, RunningStart>>,
}

impl ServerStarts {
    pub(super) fn begin_or_join(
        self: &Arc<Self>,
        connector: &ServerConnector,
        start: ServerStart,
    ) -> RunningStart {
        let name = start.server.name.clone();
        let config_hash = start.server.config_hash();
        let mut running = self.lock();
        if let Some(same) = running
            .get(&name)
            .filter(|earlier| earlier.config_hash == config_hash)
        {
            return same.clone();
        }
        let stop = CancellationToken::new();
        let task = tokio::spawn(start_in_background(
            connector.clone(),
            start,
            stop.clone(),
            Arc::downgrade(self),
        ));
        let begun = RunningStart {
            config_hash,
            began: Instant::now(),
            stop,
            outcome: async move { task.await.unwrap_or(Err(McpError::Interrupted)) }
                .boxed()
                .shared(),
        };
        if let Some(outdated) = running.insert(name, begun.clone()) {
            outdated.stop.cancel();
        }
        begun
    }

    pub(super) fn stop(&self, server_name: &str) {
        let start = self.lock().remove(server_name);
        if let Some(start) = start {
            start.stop.cancel();
        }
    }

    pub(super) async fn stop_all(&self) {
        let running = std::mem::take(&mut *self.lock());
        let stopped = running.into_values().map(|start| {
            start.stop.cancel();
            start.outcome
        });
        join_all(stopped).await;
    }

    fn forget(&self, server_name: &str, stop: &CancellationToken) {
        let mut running = self.lock();
        if !stop.is_cancelled() {
            running.remove(server_name);
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, RunningStart>> {
        self.running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Drop for ServerStarts {
    fn drop(&mut self) {
        for start in self.lock().values() {
            start.stop.cancel();
        }
    }
}

async fn start_in_background(
    connector: ServerConnector,
    start: ServerStart,
    stop: CancellationToken,
    starts: Weak<ServerStarts>,
) -> Result<ConnectedServer, McpError> {
    let outcome = Box::pin(connector.connect_once(&start, &stop)).await;
    if let Some(starts) = starts.upgrade() {
        starts.forget(&start.server.name, &stop);
    }
    outcome
}

#[derive(Clone)]
pub(super) struct ServerConnector {
    pub(super) workspace_root: PathBuf,
    pub(super) credentials: CredentialStore,
    pub(super) catalog_cache: McpCatalogCache,
    pub(super) connections: Arc<ConnectionPool>,
    pub(super) failed_connections: Arc<FailedConnections>,
}

impl ServerConnector {
    async fn connect_once(
        &self,
        start: &ServerStart,
        stop: &CancellationToken,
    ) -> Result<ConnectedServer, McpError> {
        let server = &start.server;
        let config_hash = server.config_hash();
        if let Some(connected) = self
            .connections
            .reuse(&server.name, &config_hash, start.idle_timeout)
            .await
        {
            return Ok(connected);
        }
        let connected = self.connect(start, stop).await;
        match &connected {
            Ok(connected) => {
                self.connections
                    .insert(
                        &server.name,
                        config_hash,
                        connected.clone(),
                        start.idle_timeout,
                    )
                    .await;
            }
            Err(error) if error.is_server_failure() => {
                self.failed_connections
                    .record(&server.name, config_hash, error.to_string())
                    .await;
            }
            Err(_) => {}
        }
        connected
    }

    async fn connect(
        &self,
        start: &ServerStart,
        stop: &CancellationToken,
    ) -> Result<ConnectedServer, McpError> {
        let server = &start.server;
        let transport: Arc<dyn McpTransport> = match server.transport {
            McpTransportKind::Stdio => {
                Arc::new(StdioMcpTransport::connect(server, &self.workspace_root)?)
            }
            McpTransportKind::Http => {
                Arc::new(HttpMcpTransport::connect(server, &self.credentials).await?)
            }
        };
        match load_tools(server, transport.as_ref(), stop).await {
            Ok(list) => {
                self.catalog_cache
                    .save(&server.name, &server.config_hash(), &list, start.now);
                Ok(ConnectedServer { transport, list })
            }
            Err(error) => {
                transport.close().await;
                Err(error)
            }
        }
    }
}

async fn load_tools(
    server: &McpServerConfig,
    transport: &dyn McpTransport,
    stop: &CancellationToken,
) -> Result<ToolList, McpError> {
    let timeout = server.first_contact_limit();
    initialize_session(transport, timeout, stop).await?;
    list_all_tools(&server.name, transport, timeout, stop).await
}
