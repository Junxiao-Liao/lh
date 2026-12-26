use std::{
    collections::HashMap,
    sync::{Arc, Weak, atomic::Ordering},
    time::{Duration, Instant},
};

use tokio::sync::Mutex;
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::mcp::{
    error::McpError,
    protocol::McpTransport,
    types::{McpToolDescriptor, ToolList},
};

#[derive(Clone)]
pub(super) struct ConnectedServer {
    pub(super) transport: Arc<dyn McpTransport>,
    pub(super) list: ToolList,
}

impl ConnectedServer {
    pub(super) fn tool(
        &self,
        server_name: &str,
        tool_name: &str,
    ) -> Result<&McpToolDescriptor, McpError> {
        self.list
            .tools
            .iter()
            .find(|descriptor| descriptor.tool == tool_name)
            .ok_or_else(|| McpError::ToolNotFound {
                server: server_name.to_owned(),
                tool: tool_name.to_owned(),
            })
    }
}

struct PooledConnection {
    config_hash: String,
    server: ConnectedServer,
    idle_timeout: Option<Duration>,
    last_used: Instant,
    _idle_watch: Option<DropGuard>,
}

impl PooledConnection {
    fn is_same_as(&self, server: &ConnectedServer) -> bool {
        Arc::ptr_eq(&self.server.transport, &server.transport)
    }

    fn is_in_use(&self) -> bool {
        Arc::strong_count(&self.server.transport) > 1
    }

    fn is_current(&self, config_hash: &str) -> bool {
        self.config_hash == config_hash && self.server.transport.is_alive()
    }

    fn remaining_idle_time(&self) -> Option<Duration> {
        self.idle_timeout
            .map(|limit| limit.saturating_sub(self.last_used.elapsed()))
    }
}

#[derive(Default)]
pub(super) struct ConnectionPool {
    connections: Mutex<HashMap<String, PooledConnection>>,
}

impl ConnectionPool {
    pub(super) async fn insert(
        self: &Arc<Self>,
        server_name: &str,
        config_hash: String,
        server: ConnectedServer,
        idle_timeout: Option<Duration>,
    ) {
        let mut connections = self.connections.lock().await;
        connections.insert(
            server_name.to_owned(),
            PooledConnection {
                config_hash,
                server,
                idle_timeout,
                last_used: Instant::now(),
                _idle_watch: idle_timeout.map(|_| self.watch_until_idle(server_name)),
            },
        );
    }

    pub(super) async fn reuse(
        self: &Arc<Self>,
        server_name: &str,
        config_hash: &str,
        idle_timeout: Option<Duration>,
    ) -> Option<ConnectedServer> {
        let outdated = {
            let mut connections = self.connections.lock().await;
            let connection = connections.get_mut(server_name)?;
            if connection.is_current(config_hash) {
                connection.last_used = Instant::now();
                if connection.idle_timeout != idle_timeout {
                    connection.idle_timeout = idle_timeout;
                    connection._idle_watch =
                        idle_timeout.map(|_| self.watch_until_idle(server_name));
                }
                return Some(connection.server.clone());
            }
            connections.remove(server_name)?
        };
        outdated.server.transport.close().await;
        None
    }

    pub(super) async fn tools(
        &self,
        server_name: &str,
        config_hash: &str,
    ) -> Option<Vec<McpToolDescriptor>> {
        self.connections
            .lock()
            .await
            .get(server_name)
            .filter(|connection| connection.config_hash == config_hash)
            .map(|connection| connection.server.list.tools.clone())
    }

    pub(super) async fn tools_changed(&self, server_name: &str, config_hash: &str) -> bool {
        self.connections
            .lock()
            .await
            .get(server_name)
            .is_some_and(|connection| {
                connection.is_current(config_hash)
                    && connection
                        .server
                        .transport
                        .tools_changed()
                        .load(Ordering::Acquire)
            })
    }

    pub(super) async fn replace_tools(
        &self,
        server_name: &str,
        listed_by: &ConnectedServer,
        list: &ToolList,
    ) {
        let mut connections = self.connections.lock().await;
        if let Some(connection) = connections
            .get_mut(server_name)
            .filter(|connection| connection.is_same_as(listed_by))
        {
            connection.server.list = list.clone();
            connection.last_used = Instant::now();
        }
    }

    pub(super) async fn mark_used(&self, server_name: &str) {
        if let Some(connection) = self.connections.lock().await.get_mut(server_name) {
            connection.last_used = Instant::now();
        }
    }

    pub(super) async fn discard(&self, server_name: &str, broken: &ConnectedServer) -> bool {
        let removed = {
            let mut connections = self.connections.lock().await;
            let is_pooled = connections
                .get(server_name)
                .is_some_and(|connection| connection.is_same_as(broken));
            is_pooled.then(|| connections.remove(server_name)).flatten()
        };
        let Some(connection) = removed else {
            return false;
        };
        connection.server.transport.close().await;
        true
    }

    pub(super) async fn close_all(&self) {
        let removed: Vec<PooledConnection> = self
            .connections
            .lock()
            .await
            .drain()
            .map(|(_, connection)| connection)
            .collect();
        futures_util::future::join_all(
            removed
                .iter()
                .map(|connection| connection.server.transport.close()),
        )
        .await;
    }

    fn watch_until_idle(self: &Arc<Self>, server_name: &str) -> DropGuard {
        let stop = CancellationToken::new();
        tokio::spawn(close_once_idle(
            Arc::downgrade(self),
            server_name.to_owned(),
            stop.clone(),
        ));
        stop.drop_guard()
    }

    async fn close_if_idle(&self, server_name: &str) -> Option<Duration> {
        let idle = {
            let mut connections = self.connections.lock().await;
            let connection = connections.get_mut(server_name)?;
            if connection.is_in_use() {
                connection.last_used = Instant::now();
            }
            let remaining = connection.remaining_idle_time()?;
            if !remaining.is_zero() {
                return Some(remaining);
            }
            connections.remove(server_name)?
        };
        idle.server.transport.close().await;
        None
    }
}

async fn close_once_idle(pool: Weak<ConnectionPool>, server_name: String, stop: CancellationToken) {
    while let Some(remaining) = remaining_or_close(&pool, &server_name).await {
        tokio::select! {
            () = stop.cancelled() => return,
            () = tokio::time::sleep(remaining) => {}
        }
    }
}

async fn remaining_or_close(pool: &Weak<ConnectionPool>, server_name: &str) -> Option<Duration> {
    pool.upgrade()?.close_if_idle(server_name).await
}
