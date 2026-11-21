//! An extension-registered catalog reader: drives the state's `read-catalog`
//! event and parses the returned entries. The reader receives the body core
//! fetched; it gets no network, credential or effect reach — any primitive
//! request fails closed.

use std::sync::Arc;

use serde_json::{Value as Json, json};

use crate::{
    extensions::lua::{EffectHandler, ExtensionRuntime},
    provider::{CatalogRead, CatalogReader, ModelEntry, ThinkingStyle},
};

pub struct ExtensionCatalogReader {
    runtime: Arc<ExtensionRuntime>,
    name: String,
}

impl ExtensionCatalogReader {
    pub fn new(runtime: Arc<ExtensionRuntime>, name: impl Into<String>) -> Self {
        Self {
            runtime,
            name: name.into(),
        }
    }
}

#[async_trait::async_trait]
impl CatalogReader for ExtensionCatalogReader {
    async fn read(&self, body: &str) -> Result<CatalogRead, String> {
        let payload = json!({"name": self.name, "body": body});
        let mut effects = ReaderEffects;
        let result = self
            .runtime
            .dispatch("read-catalog", payload, &mut effects)
            .await
            .map_err(|error| error.to_string())?;
        parse_entries(&result)
    }
}

struct ReaderEffects;

#[async_trait::async_trait]
impl EffectHandler for ReaderEffects {
    async fn handle(&mut self, primitive: &str, _arguments: &Json) -> Result<Json, String> {
        Err(format!(
            "a catalog reader may not call primitive {primitive}"
        ))
    }
}

fn parse_entries(value: &Json) -> Result<CatalogRead, String> {
    let items = value
        .as_array()
        .ok_or_else(|| "a catalog reader must return a list of entries".to_owned())?;
    let mut read = CatalogRead::default();
    for (index, item) in items.iter().enumerate() {
        let Some(id) = item["id"].as_str() else {
            read.skipped.push(format!("entry {index} has no id"));
            continue;
        };
        let thinking_levels = item["thinking_levels"]
            .as_array()
            .map(|levels| {
                levels
                    .iter()
                    .filter_map(Json::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        read.entries.push(ModelEntry {
            id: id.to_owned(),
            display_name: item["display_name"].as_str().map(str::to_owned),
            context_window: item["context_window"].as_u64(),
            output_limit: item["output_limit"].as_u64(),
            thinking_levels,
            thinking_style: item["thinking_style"].as_str().and_then(ThinkingStyle::parse),
            input_image: item["input_image"].as_bool().or_else(|| {
                item["input_image"].as_i64().map(|value| value != 0)
            }),
        });
    }
    Ok(read)
}