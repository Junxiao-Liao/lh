use std::time::Duration;

use futures_util::future::join_all;

use crate::mcp::{
    catalog::search_catalog,
    error::McpError,
    types::{McpSearchResults, McpServerConfig, McpToolDescriptor, UnavailableServer},
};

use super::{McpCallContext, McpClientManager, McpToolSearch, connection_pool::ConnectedServer};

const PATIENCE_WITH_ONE_OF_ALL_SERVERS: Duration = Duration::from_secs(10);

enum CatalogSource {
    Known(Vec<McpToolDescriptor>),
    OpenConnection(ConnectedServer),
    ApprovedConnection,
}

struct SearchFailure {
    server: String,
    error: McpError,
}

impl McpClientManager {
    pub(in crate::mcp) async fn search_tools(
        &self,
        search: &McpToolSearch<'_>,
        context: &McpCallContext<'_>,
    ) -> Result<McpSearchResults, McpError> {
        let servers = self.searched_servers(search).await?;
        let patience = search
            .server_filter
            .is_none()
            .then_some(PATIENCE_WITH_ONE_OF_ALL_SERVERS);
        let mut sources = Vec::with_capacity(servers.len());
        for server in &servers {
            let source = self.catalog_source(server, search, context).await;
            sources.push((server, uninterrupted(source)?));
        }
        let catalogs = join_all(
            sources
                .into_iter()
                .map(|(server, source)| self.load_catalog(server, source, patience, context)),
        )
        .await;
        let mut tools = Vec::new();
        let mut failures = Vec::new();
        for (server, catalog) in servers.iter().zip(catalogs) {
            match uninterrupted(catalog)? {
                Ok(found) => tools.extend(found),
                Err(error) => failures.push(SearchFailure {
                    server: server.name.clone(),
                    error,
                }),
            }
        }
        if !failures.is_empty() && failures.len() == servers.len() {
            return Err(every_server_failed(failures));
        }
        let matches = search_catalog(tools, search);
        Ok(McpSearchResults {
            tools: matches.tools,
            more_matches: matches.more,
            unavailable: failures.into_iter().map(unavailable_server).collect(),
        })
    }

    async fn searched_servers(
        &self,
        search: &McpToolSearch<'_>,
    ) -> Result<Vec<McpServerConfig>, McpError> {
        let enabled = self.servers.list_enabled().await?;
        Ok(enabled
            .into_iter()
            .filter(|server| {
                search
                    .server_filter
                    .is_none_or(|filter| server.name.eq_ignore_ascii_case(filter))
            })
            .collect())
    }

    async fn catalog_source(
        &self,
        server: &McpServerConfig,
        search: &McpToolSearch<'_>,
        context: &McpCallContext<'_>,
    ) -> Result<CatalogSource, McpError> {
        if !search.refresh
            && let Some(cached) = self
                .connector
                .catalog_cache
                .load(&server.name, &server.config_hash())
                .filter(|cached| cached.is_recent(context.now))
        {
            return Ok(CatalogSource::Known(cached.tools));
        }
        if let Some(connected) = self.reuse_connection(server, context).await? {
            return Ok(if search.refresh {
                CatalogSource::OpenConnection(connected)
            } else {
                CatalogSource::Known(connected.tools)
            });
        }
        if search.server_filter.is_some() {
            self.wait_until_next_attempt(server, context).await?;
        } else if let Some(pause) = self.retry_pause(server).await {
            return Err(McpError::WaitingToRetry {
                reason: pause.reason,
                seconds: pause.remaining.as_secs() + 1,
            });
        }
        self.approve_connection(server, context).await?;
        Ok(CatalogSource::ApprovedConnection)
    }

    async fn load_catalog(
        &self,
        server: &McpServerConfig,
        source: Result<CatalogSource, McpError>,
        patience: Option<Duration>,
        context: &McpCallContext<'_>,
    ) -> Result<Vec<McpToolDescriptor>, McpError> {
        match source? {
            CatalogSource::Known(tools) => Ok(tools),
            CatalogSource::OpenConnection(connected) => {
                self.list_tools_again(server, connected, patience, context)
                    .await
            }
            CatalogSource::ApprovedConnection => {
                Ok(self.open_connection(server, patience, context).await?.tools)
            }
        }
    }
}

fn uninterrupted<T>(result: Result<T, McpError>) -> Result<Result<T, McpError>, McpError> {
    match result {
        Err(McpError::Interrupted) => Err(McpError::Interrupted),
        other => Ok(other),
    }
}

fn unavailable_server(failure: SearchFailure) -> UnavailableServer {
    UnavailableServer {
        server: failure.server,
        reason: failure.error.to_string(),
    }
}

fn every_server_failed(mut failures: Vec<SearchFailure>) -> McpError {
    match failures.pop() {
        Some(only) if failures.is_empty() => only.error,
        last => McpError::NoServerAvailable {
            servers: failures
                .into_iter()
                .chain(last)
                .map(unavailable_server)
                .collect(),
        },
    }
}
