use rust_i18n::t;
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
        let cancel = tokio_util::sync::CancellationToken::new();
        let result = self
            .runtime
            .dispatch("read-catalog", payload, &mut effects, &cancel)
            .await
            .map_err(|error| error.to_string())?;
        parse_entries(&result)
    }
}

struct ReaderEffects;

#[async_trait::async_trait]
impl EffectHandler for ReaderEffects {
    async fn handle(&mut self, primitive: &str, _arguments: &Json) -> Result<Json, String> {
        Err(t!(
            crate::extensions::strings::CATALOG_READER_PRIMITIVE_FORBIDDEN,
            primitive = primitive
        )
        .to_string())
    }
}

fn parse_entries(value: &Json) -> Result<CatalogRead, String> {
    let items = value
        .as_array()
        .ok_or_else(|| t!(crate::extensions::strings::CATALOG_READER_RETURN_TYPE).to_string())?;
    let mut read = CatalogRead::default();
    for (index, item) in items.iter().enumerate() {
        let Some(id) = item["id"].as_str() else {
            read.skipped.push(
                t!(
                    crate::extensions::strings::CATALOG_ENTRY_NO_ID,
                    index = index.to_string()
                )
                .to_string(),
            );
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
            thinking_style: item["thinking_style"]
                .as_str()
                .and_then(ThinkingStyle::parse),
            input_image: item["input_image"]
                .as_bool()
                .or_else(|| item["input_image"].as_i64().map(|value| value != 0)),
            format: item["format"].as_str().map(str::to_owned),
        });
    }
    Ok(read)
}
