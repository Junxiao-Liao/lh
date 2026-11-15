//! Catalog fetch and cache. The declared catalog URL is fetched with the
//! blocking client on a blocking thread, parsed by the named reader and cached
//! as tables. When the network is unavailable the cache serves; an unreachable
//! catalog with no cache is an actionable error naming the provider.

use crate::{
    provider::{
        ModelEntry, ProviderDeclaration, ProviderError,
        catalog::{reader::ReaderRegistry, store::CatalogStore},
        formats::classify_status,
        http::{HttpClient, HttpRequest},
    },
    store::TimestampMs,
};

#[derive(Clone)]
pub struct CatalogFetcher {
    http: HttpClient,
    store: CatalogStore,
    readers: ReaderRegistry,
}

impl CatalogFetcher {
    pub fn new(http: HttpClient, store: CatalogStore, readers: ReaderRegistry) -> Self {
        Self {
            http,
            store,
            readers,
        }
    }

    pub fn readers(&self) -> &ReaderRegistry {
        &self.readers
    }

    pub fn readers_mut(&mut self) -> &mut ReaderRegistry {
        &mut self.readers
    }

    /// Fetches and caches the catalog, falling back to the cache on a transport
    /// failure. A non-2xx response is a catalog failure, not a cache fallback.
    pub async fn fetch(
        &self,
        declaration: &ProviderDeclaration,
        auth_headers: Vec<(String, String)>,
        now: TimestampMs,
    ) -> Result<Vec<ModelEntry>, ProviderError> {
        let provider = declaration.id.clone();
        let reader = self
            .readers
            .resolve(&declaration.catalog_reader)
            .ok_or_else(|| {
                ProviderError::catalog(
                    &provider,
                    format!("unknown catalog reader {}", declaration.catalog_reader),
                )
            })?;

        let url = declaration.catalog_url.clone();
        let http = self.http.clone();
        let outcome = tokio::task::spawn_blocking(move || {
            let mut request = HttpRequest::get(url);
            for (name, value) in auth_headers {
                request = request.with_header(&name, &value);
            }
            http.send(&request)
        })
        .await
        .map_err(|error| ProviderError::catalog(&provider, error.to_string()))?;

        match outcome {
            Ok(response) if response.status < 400 => {
                let read = reader
                    .read(&response.body)
                    .await
                    .map_err(|detail| ProviderError::catalog(&provider, detail))?;
                self.store
                    .write(&provider, &read.entries, &declaration.catalog_url, now)
                    .await
                    .map_err(|error| ProviderError::catalog(&provider, error.to_string()))?;
                Ok(read.entries)
            }
            Ok(response) => Err(classify_status(&provider, response.status, &response.body)),
            Err(error) => {
                self.cached_or_unreachable(&provider, &error.to_string())
                    .await
            }
        }
    }

    pub async fn cached(
        &self,
        provider_id: &str,
    ) -> Result<Option<Vec<ModelEntry>>, ProviderError> {
        Ok(self
            .store
            .read(provider_id)
            .await
            .map_err(|error| ProviderError::catalog(provider_id, error.to_string()))?
            .map(|catalog| catalog.entries))
    }

    async fn cached_or_unreachable(
        &self,
        provider: &str,
        detail: &str,
    ) -> Result<Vec<ModelEntry>, ProviderError> {
        match self.cached(provider).await? {
            Some(entries) => Ok(entries),
            None => Err(ProviderError::catalog(
                provider,
                format!("catalog unreachable and no cache is available: {detail}"),
            )),
        }
    }
}
