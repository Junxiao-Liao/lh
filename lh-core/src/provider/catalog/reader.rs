//! A catalog reader parses a body core fetched and returns model entries; it
//! never performs the request, so extension code gets no network reach. The
//! registry is open: core ships one shape-based reader and an extension may
//! register another by name.

use std::{collections::HashMap, sync::Arc};

use crate::provider::ModelEntry;

#[derive(Clone, Debug, Default)]
pub struct CatalogRead {
    pub entries: Vec<ModelEntry>,
    pub skipped: Vec<String>,
}

#[async_trait::async_trait]
pub trait CatalogReader: Send + Sync {
    /// Parses the whole body. A malformed entry is reported in `skipped` and
    /// dropped; an unparseable body is an error.
    async fn read(&self, body: &str) -> Result<CatalogRead, String>;
}

#[derive(Clone, Default)]
pub struct ReaderRegistry {
    readers: HashMap<String, Arc<dyn CatalogReader>>,
}

impl ReaderRegistry {
    pub fn new() -> Self {
        let mut registry = Self::default();
        registry.register(
            super::shape_reader::CORE_READER_NAME,
            Arc::new(super::shape_reader::ShapeReader),
        );
        registry
    }

    pub fn register(&mut self, name: impl Into<String>, reader: Arc<dyn CatalogReader>) {
        self.readers.insert(name.into(), reader);
    }

    pub fn resolve(&self, name: &str) -> Option<Arc<dyn CatalogReader>> {
        self.readers.get(name).cloned()
    }
}
