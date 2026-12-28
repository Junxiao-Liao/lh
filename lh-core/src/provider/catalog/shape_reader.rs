use rust_i18n::t;
use serde_json::Value;

use super::{
    capabilities::infer_thinking,
    reader::{CatalogRead, CatalogReader},
};
use crate::provider::ModelEntry;

pub(crate) const CORE_READER_NAME: &str = "openai-list";

pub(super) struct ShapeReader;

#[async_trait::async_trait]
impl CatalogReader for ShapeReader {
    async fn read(&self, body: &str) -> Result<CatalogRead, String> {
        let value: Value = serde_json::from_str(body).map_err(|error| {
            t!(
                crate::provider::strings::CATALOG_NOT_JSON,
                error = error.to_string()
            )
            .to_string()
        })?;
        if let Some(array) = value.as_array() {
            Ok(read_entries(array, "id", "display_name"))
        } else if let Some(array) = value.get("data").and_then(Value::as_array) {
            Ok(read_entries(array, "id", "name"))
        } else if let Some(array) = value.get("models").and_then(Value::as_array) {
            Ok(read_entries(array, "slug", "display_name"))
        } else {
            Err(t!(crate::provider::strings::CATALOG_SHAPE).to_string())
        }
    }
}

fn read_entries(array: &[Value], id_field: &str, name_field: &str) -> CatalogRead {
    let mut read = CatalogRead::default();
    for (index, item) in array.iter().enumerate() {
        let Some(id) = item.get(id_field).and_then(Value::as_str) else {
            read.skipped.push(
                t!(
                    crate::provider::strings::CATALOG_ENTRY_NO_ID,
                    index = index.to_string(),
                    field = id_field
                )
                .to_string(),
            );
            continue;
        };
        if id.is_empty() {
            read.skipped.push(
                t!(
                    crate::provider::strings::CATALOG_ENTRY_EMPTY_ID,
                    index = index.to_string(),
                    field = id_field
                )
                .to_string(),
            );
            continue;
        }
        let (thinking_levels, thinking_style) = infer_thinking(id, Some(item));
        read.entries.push(ModelEntry {
            id: id.to_owned(),
            display_name: item
                .get(name_field)
                .and_then(Value::as_str)
                .or_else(|| item.get("display_name").and_then(Value::as_str))
                .map(str::to_owned),
            context_window: ["context_length", "context_window", "max_input_tokens"]
                .into_iter()
                .filter_map(|field| item.get(field).and_then(Value::as_u64))
                .find(|window| *window > 0),
            output_limit: [
                "/max_tokens",
                "/max_completion_tokens",
                "/top_provider/max_completion_tokens",
            ]
            .into_iter()
            .find_map(|field| item.pointer(field).and_then(Value::as_u64)),
            thinking_levels,
            thinking_style,
            input_image: item
                .pointer("/architecture/input_modalities")
                .and_then(Value::as_array)
                .map(|modalities| {
                    modalities
                        .iter()
                        .any(|modality| modality.as_str() == Some("image"))
                }),
            format: item
                .get("endpoints")
                .and_then(Value::as_array)
                .filter(|endpoints| {
                    endpoints.iter().any(|endpoint| {
                        endpoint
                            .as_str()
                            .is_some_and(|endpoint| endpoint.ends_with("/responses"))
                    })
                })
                .map(|_| "responses".to_owned()),
        });
    }
    read
}
