use std::{collections::HashMap, sync::Arc};

use rust_i18n::t;

use super::orm::{ModelCatalogRow, ModelEntryRow, ModelThinkingLevelRow, ThinkingStyleRow};
use crate::{
    provider::{
        ModelEntry, ProviderSet, infer_thinking,
        strings::{CATALOG_DROP, CATALOG_READ, CATALOG_WRITE},
    },
    store::{DatabaseError, LazyDatabase, TimestampMs, begin_write_tx, failure},
};

#[derive(Debug)]
pub enum CatalogError {
    Database(DatabaseError),
}

impl From<DatabaseError> for CatalogError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl std::fmt::Display for CatalogError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(source) => write!(formatter, "{source}"),
        }
    }
}

impl std::error::Error for CatalogError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
        }
    }
}

#[derive(Clone, Debug)]
pub struct CachedCatalog {
    pub fetched_at_ms: TimestampMs,
    pub entries: Vec<ModelEntry>,
}

#[derive(Clone)]
pub struct CatalogStore {
    database: LazyDatabase,
    declared: Arc<ProviderSet>,
}

impl CatalogStore {
    pub(crate) fn new(database: LazyDatabase, declared: ProviderSet) -> Self {
        Self {
            database,
            declared: Arc::new(declared),
        }
    }

    pub async fn model(&self, reference: &str) -> Option<ModelEntry> {
        let (provider_id, model_id) = reference.split_once('/')?;
        let fetched = self
            .read(provider_id)
            .await
            .ok()
            .flatten()
            .and_then(|catalog| find_model(catalog.entries, model_id));
        let declared = self
            .declared
            .get(provider_id)
            .and_then(|provider| find_model(provider.models.clone(), model_id));
        match (fetched, declared) {
            (Some(fetched), Some(declared)) => Some(fetched.completed_by(declared)),
            (fetched, declared) => fetched.or(declared),
        }
    }

    pub async fn thinking_levels(&self, reference: &str) -> Vec<String> {
        self.model(reference)
            .await
            .map(|entry| entry.thinking_levels)
            .filter(|levels| !levels.is_empty())
            .unwrap_or_else(|| infer_thinking(reference, None).0)
    }

    pub async fn read(&self, provider_id: &str) -> Result<Option<CachedCatalog>, CatalogError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(CatalogError::Database)?
        else {
            return Ok(None);
        };
        let catalogs = ModelCatalogRow::filter_by_provider_id(provider_id.to_owned())
            .exec(&mut *db)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_READ),
            ))?;
        let Some(catalog) = catalogs.into_iter().next() else {
            return Ok(None);
        };
        let rows = ModelEntryRow::filter_by_provider_id(provider_id.to_owned())
            .exec(&mut *db)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_READ),
            ))?;
        let level_rows = ModelThinkingLevelRow::filter_by_provider_id(provider_id.to_owned())
            .exec(&mut *db)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_READ),
            ))?;
        let mut levels_by_model: HashMap<String, Vec<(i64, String)>> = HashMap::new();
        for level_row in level_rows {
            levels_by_model
                .entry(level_row.model_id)
                .or_default()
                .push((level_row.position, level_row.level));
        }
        let entries = rows
            .into_iter()
            .map(|row| {
                let mut pairs = levels_by_model.remove(&row.model_id).unwrap_or_default();
                pairs.sort_by_key(|(pos, _)| *pos);
                let thinking_levels = pairs.into_iter().map(|(_, level)| level).collect();
                entry_from_row(row, thinking_levels)
            })
            .collect();
        Ok(Some(CachedCatalog {
            fetched_at_ms: catalog.fetched_at_ms,
            entries,
        }))
    }

    pub async fn write(
        &self,
        provider_id: &str,
        entries: &[ModelEntry],
        source_url: &str,
        now: TimestampMs,
    ) -> Result<(), CatalogError> {
        let mut db = self
            .database
            .writable()
            .await
            .map_err(CatalogError::Database)?;
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_WRITE),
            ))?;
        ModelThinkingLevelRow::filter_by_provider_id(provider_id.to_owned())
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_WRITE),
            ))?;
        ModelEntryRow::filter_by_provider_id(provider_id.to_owned())
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_WRITE),
            ))?;
        ModelCatalogRow::filter_by_provider_id(provider_id.to_owned())
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_WRITE),
            ))?;
        toasty::create!(ModelCatalogRow {
            provider_id: provider_id.to_owned(),
            fetched_at_ms: now,
            source_url: source_url.to_owned(),
        })
        .exec(&mut tx)
        .await
        .map_err(failure::<CatalogError>(
            self.database.path(),
            t!(CATALOG_WRITE),
        ))?;
        for entry in entries {
            toasty::create!(ModelEntryRow {
                provider_id: provider_id.to_owned(),
                model_id: entry.id.clone(),
                display_name: entry.display_name.clone(),
                context_window: entry.context_window.map(|value| value as i64),
                output_limit: entry.output_limit.map(|value| value as i64),
                thinking_style: entry.thinking_style.map(ThinkingStyleRow::from),
                input_image: entry.input_image,
                format: entry.format.clone(),
            })
            .exec(&mut tx)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_WRITE),
            ))?;
            for (position, level) in entry.thinking_levels.iter().enumerate() {
                toasty::create!(ModelThinkingLevelRow {
                    provider_id: provider_id.to_owned(),
                    model_id: entry.id.clone(),
                    position: position as i64,
                    level: level.clone(),
                })
                .exec(&mut tx)
                .await
                .map_err(failure::<CatalogError>(
                    self.database.path(),
                    t!(CATALOG_WRITE),
                ))?;
            }
        }
        tx.commit().await.map_err(failure::<CatalogError>(
            self.database.path(),
            t!(CATALOG_WRITE),
        ))?;
        Ok(())
    }

    pub async fn drop(&self, provider_id: &str) -> Result<(), CatalogError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(CatalogError::Database)?
        else {
            return Ok(());
        };
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_DROP),
            ))?;
        ModelThinkingLevelRow::filter_by_provider_id(provider_id.to_owned())
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_DROP),
            ))?;
        ModelEntryRow::filter_by_provider_id(provider_id.to_owned())
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_DROP),
            ))?;
        ModelCatalogRow::filter_by_provider_id(provider_id.to_owned())
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_DROP),
            ))?;
        tx.commit().await.map_err(failure::<CatalogError>(
            self.database.path(),
            t!(CATALOG_DROP),
        ))?;
        Ok(())
    }
}

fn find_model(entries: Vec<ModelEntry>, model_id: &str) -> Option<ModelEntry> {
    entries.into_iter().find(|entry| entry.id == model_id)
}

fn entry_from_row(row: ModelEntryRow, thinking_levels: Vec<String>) -> ModelEntry {
    ModelEntry {
        id: row.model_id,
        display_name: row.display_name,
        context_window: row.context_window.map(|value| value as u64),
        output_limit: row.output_limit.map(|value| value as u64),
        thinking_levels,
        thinking_style: row.thinking_style.map(Into::into),
        input_image: row.input_image,
        format: row.format,
    }
}
