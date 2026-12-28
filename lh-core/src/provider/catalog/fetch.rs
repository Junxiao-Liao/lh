use crate::{
    provider::{
        ModelEntry, ProviderDeclaration, ProviderError, ProviderErrorKind,
        catalog::{CORE_READER_NAME, reader::ReaderRegistry, store::CatalogStore},
        http::{HttpClient, HttpRequest, LookupRequest, look_up},
    },
    store::TimestampMs,
};
use rust_i18n::t;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

const PAUSE_AFTER_FAILURE: Duration = Duration::from_secs(600);

#[derive(Clone)]
pub struct CatalogFetcher {
    http: HttpClient,
    store: CatalogStore,
    readers: ReaderRegistry,
    failed_at: Arc<Mutex<HashMap<String, Instant>>>,
}

impl CatalogFetcher {
    pub fn new(http: HttpClient, store: CatalogStore, readers: ReaderRegistry) -> Self {
        Self {
            http,
            store,
            readers,
            failed_at: Arc::default(),
        }
    }

    pub(in crate::provider) fn store(&self) -> &CatalogStore {
        &self.store
    }

    pub fn readers(&self) -> &ReaderRegistry {
        &self.readers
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

        let mut request = HttpRequest::get(url.clone()).within_lookup_time();
        for (name, value) in auth_headers {
            request = request.with_header(&name, &value);
        }
        let outcome = look_up(&LookupRequest {
            http: &self.http,
            provider: &provider,
            model: None,
            request: &request,
        })
        .await;

        match outcome {
            Ok(response) => {
                let read = reader
                    .read(&response.body)
                    .await
                    .map_err(|detail| ProviderError::catalog(&provider, detail))?;
                let entries = declaration.complete(read.entries);
                self.store
                    .write(&provider, &entries, &url, now)
                    .await
                    .map_err(|error| ProviderError::catalog(&provider, error.to_string()))?;
                Ok(entries)
            }
            Err(error)
                if matches!(
                    error.kind,
                    ProviderErrorKind::Network | ProviderErrorKind::Untrusted
                ) =>
            {
                self.cached_or_unreachable(&provider, &error.message).await
            }
            Err(error) => Err(error),
        }
    }

    pub(in crate::provider) async fn known_models(
        &self,
        declaration: &ProviderDeclaration,
        auth_headers: Vec<(String, String)>,
        now: TimestampMs,
        on_failure: impl FnOnce(&ProviderError) + Send,
    ) -> Vec<ModelEntry> {
        if declaration.catalog_url.is_none() {
            return Vec::new();
        }
        if let Ok(Some(entries)) = self.cached(&declaration.id).await {
            return entries;
        }
        if self.failed_recently(&declaration.id) {
            return Vec::new();
        }
        match self.fetch(declaration, auth_headers, now).await {
            Ok(entries) => entries,
            Err(error) => {
                self.failed_at
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(declaration.id.clone(), Instant::now());
                on_failure(&error);
                Vec::new()
            }
        }
    }

    fn failed_recently(&self, provider_id: &str) -> bool {
        self.failed_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(provider_id)
            .is_some_and(|failed_at| failed_at.elapsed() < PAUSE_AFTER_FAILURE)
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
