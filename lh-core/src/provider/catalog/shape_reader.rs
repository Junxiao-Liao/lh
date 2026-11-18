//! The core shape-based catalog reader. It detects the common `data[].id` list
//! (OpenAI, OpenRouter and compatible services) and the subscription
//! `models[].slug` list, extracting the id and best-effort metadata. A provider
//! that publishes no limits leaves them unknown; thinking levels are left empty
//! unless a richer reader supplies them.

use serde_json::Value;

use super::reader::{CatalogRead, CatalogReader};
use crate::provider::ModelEntry;

pub const CORE_READER_NAME: &str = "openai-list";

pub struct ShapeReader;

#[async_trait::async_trait]
impl CatalogReader for ShapeReader {
    async fn read(&self, body: &str) -> Result<CatalogRead, String> {
        let value: Value = serde_json::from_str(body)
            .map_err(|error| format!("catalog body is not JSON: {error}"))?;
        if let Some(array) = value.get("data").and_then(Value::as_array) {
            Ok(read_entries(array, "id", "name"))
        } else if let Some(array) = value.get("models").and_then(Value::as_array) {
            Ok(read_entries(array, "slug", "display_name"))
        } else {
            Err("unrecognized catalog shape: expected a data[] or models[] list".to_owned())
        }
    }
}

fn read_entries(array: &[Value], id_field: &str, name_field: &str) -> CatalogRead {
    let mut read = CatalogRead::default();
    for (index, item) in array.iter().enumerate() {
        let Some(id) = item.get(id_field).and_then(Value::as_str) else {
            read.skipped
                .push(format!("entry {index} has no {id_field}"));
            continue;
        };
        if id.is_empty() {
            read.skipped
                .push(format!("entry {index} has an empty {id_field}"));
            continue;
        }
        read.entries.push(ModelEntry {
            id: id.to_owned(),
            display_name: item
                .get(name_field)
                .and_then(Value::as_str)
                .map(str::to_owned),
            context_window: item
                .get("context_length")
                .and_then(Value::as_u64)
                .or_else(|| item.get("context_window").and_then(Value::as_u64)),
            output_limit: item.get("max_tokens").and_then(Value::as_u64).or_else(|| {
                item.pointer("/top_provider/max_completion_tokens")
                    .and_then(Value::as_u64)
            }),
            thinking_levels: Vec::new(),
            thinking_style: None,
            input_image: item
                .pointer("/architecture/input_modalities")
                .and_then(Value::as_array)
                .map(|modalities| {
                    modalities
                        .iter()
                        .any(|modality| modality.as_str() == Some("image"))
                }),
        });
    }
    read
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[tokio::test]
    async fn the_data_shape_reads_ids_and_metadata() {
        let body = r#"{"data":[{"id":"m1","name":"Model One","context_length":8192},{"id":"m2"}]}"#;
        let read = ShapeReader.read(body).await.unwrap();
        assert_eq!(read.entries.len(), 2);
        assert_eq!(read.entries[0].id, "m1");
        assert_eq!(read.entries[0].context_window, Some(8192));
        assert_eq!(read.entries[1].context_window, None);
        assert!(read.skipped.is_empty());
    }

    #[tokio::test]
    async fn the_subscription_shape_reads_slugs() {
        let body =
            r#"{"models":[{"slug":"gpt-6-luna","display_name":"Luna","visibility":"list"}]}"#;
        let read = ShapeReader.read(body).await.unwrap();
        assert_eq!(read.entries[0].id, "gpt-6-luna");
        assert_eq!(read.entries[0].display_name.as_deref(), Some("Luna"));
    }

    #[tokio::test]
    async fn a_malformed_entry_is_skipped_not_fatal() {
        let body = r#"{"data":[{"id":"good"},{"name":"no id"},"bad"]}"#;
        let read = ShapeReader.read(body).await.unwrap();
        assert_eq!(read.entries.len(), 1);
        assert_eq!(read.skipped.len(), 2);
    }

    #[tokio::test]
    async fn input_modalities_become_the_vision_capability() {
        let body = r#"{"data":[{"id":"vision","architecture":{"input_modalities":["text","image"]}},{"id":"text-only","architecture":{"input_modalities":["text"]}},{"id":"unknown"}]}"#;
        let read = ShapeReader.read(body).await.unwrap();
        assert_eq!(read.entries[0].input_image, Some(true));
        assert_eq!(read.entries[1].input_image, Some(false));
        assert_eq!(read.entries[2].input_image, None);
    }

    #[tokio::test]
    async fn an_unknown_shape_fails() {
        assert!(ShapeReader.read(r#"{"items":[]}"#).await.is_err());
        assert!(ShapeReader.read("not json").await.is_err());
    }
}
