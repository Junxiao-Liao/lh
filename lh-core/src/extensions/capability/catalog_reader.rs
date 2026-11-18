//! An extension-registered catalog reader: drives the VM's `read-catalog` event
//! and parses the returned entries. The reader receives the body core fetched;
//! it gets no network, credential or effect reach — any primitive request fails
//! closed.

use std::sync::Arc;

use crate::{
    extensions::scheme::{EffectHandler, ExtensionRuntime, sexpr::Sexpr},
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
        let payload = Sexpr::List(vec![
            Sexpr::List(vec![Sexpr::symbol("name"), Sexpr::string(&self.name)]),
            Sexpr::List(vec![Sexpr::symbol("body"), Sexpr::string(body)]),
        ]);
        let mut effects = ReaderEffects;
        let result = self
            .runtime
            .dispatch("read-catalog", payload, &mut effects)
            .await
            .map_err(|error| error.to_string())?;
        if result
            .as_list()
            .and_then(|items| items.first())
            .and_then(Sexpr::as_symbol)
            == Some("error")
        {
            return Err(result.render());
        }
        parse_entries(&result)
    }
}

struct ReaderEffects;

#[async_trait::async_trait]
impl EffectHandler for ReaderEffects {
    async fn handle(&mut self, primitive: &str, _arguments: &Sexpr) -> Result<Sexpr, String> {
        Err(format!(
            "a catalog reader may not call primitive {primitive}"
        ))
    }
}

fn parse_entries(value: &Sexpr) -> Result<CatalogRead, String> {
    let items = value
        .as_list()
        .ok_or_else(|| "a catalog reader must return a list of entries".to_owned())?;
    let mut read = CatalogRead::default();
    for (index, item) in items.iter().enumerate() {
        let Some(id) = item.alist_get("id").and_then(Sexpr::as_str) else {
            read.skipped.push(format!("entry {index} has no id"));
            continue;
        };
        let thinking_levels = item
            .alist_get("thinking-levels")
            .and_then(Sexpr::as_list)
            .map(|levels| {
                levels
                    .iter()
                    .filter_map(Sexpr::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        read.entries.push(ModelEntry {
            id: id.to_owned(),
            display_name: item
                .alist_get("display-name")
                .and_then(Sexpr::as_str)
                .map(str::to_owned),
            context_window: item
                .alist_get("context-window")
                .and_then(Sexpr::as_integer)
                .map(|value| value as u64),
            output_limit: item
                .alist_get("output-limit")
                .and_then(Sexpr::as_integer)
                .map(|value| value as u64),
            thinking_levels,
            thinking_style: item
                .alist_get("thinking-style")
                .and_then(Sexpr::as_symbol)
                .and_then(ThinkingStyle::parse),
            input_image: item
                .alist_get("input-image")
                .and_then(Sexpr::as_integer)
                .map(|value| value != 0),
        });
    }
    Ok(read)
}
