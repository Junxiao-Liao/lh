use crate::{
    provider::{
        ModelEntry, ProviderDeclaration, ProviderError,
        catalog::{CORE_READER_NAME, reader::ReaderRegistry, store::CatalogStore},
        formats::classify_status,
        http::{HttpClient, HttpRequest},
    },
    store::TimestampMs,
};
use rust_i18n::t;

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

    pub(in crate::provider) fn store(&self) -> &CatalogStore {
        &self.store
    }

    pub fn readers(&self) -> &ReaderRegistry {
        &self.readers
    }

    pub fn readers_mut(&mut self) -> &mut ReaderRegistry {
        &mut self.readers
    }

    pub async fn fetch(
        &self,
        declaration: &ProviderDeclaration,
        auth_headers: Vec<(String, String)>,
        now: TimestampMs,
    ) -> Result<Vec<ModelEntry>, ProviderError> {
        let Some(url) = declaration.catalog_url.clone() else {
            return Ok(declaration.models.clone());
        };
        let provider = declaration.id.clone();
        let reader_name = declaration
            .catalog_reader
            .as_deref()
            .unwrap_or(CORE_READER_NAME);
        let reader = self.readers.resolve(reader_name).ok_or_else(|| {
            ProviderError::catalog(
                &provider,
                t!(
                    crate::provider::strings::UNKNOWN_CATALOG_READER,
                    reader = reader_name
                )
                .to_string(),
            )
        })?;

        let mut request = HttpRequest::get(url.clone());
        for (name, value) in auth_headers {
            request = request.with_header(&name, &value);
        }
        let outcome = self.http.send(&request).await;

        match outcome {
            Ok(response) if response.status < 400 => {
                let read = reader
                    .read(&response.body)
                    .await
                    .map_err(|detail| ProviderError::catalog(&provider, detail))?;
                self.store
                    .write(&provider, &read.entries, &url, now)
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
                t!(
                    crate::provider::strings::CATALOG_UNREACHABLE,
                    detail = detail
                )
                .to_string(),
            )),
        }
    }
}
