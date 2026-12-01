use rust_i18n::t;

use super::orm::{ModelCatalogRow, ModelEntryRow};
use crate::{
    provider::{
        ModelEntry, ThinkingStyle,
        strings::{CATALOG_DROP, CATALOG_READ, CATALOG_WRITE},
    },
    store::{DatabaseError, LazyDatabase, TimestampMs, failure},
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
}

impl CatalogStore {
    pub(crate) fn new(database: LazyDatabase) -> Self {
        Self { database }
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
            .exec(&mut db)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_READ),
            ))?;
        let Some(catalog) = catalogs.into_iter().next() else {
            return Ok(None);
        };
        let rows = ModelEntryRow::filter_by_provider_id(provider_id.to_owned())
            .exec(&mut db)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_READ),
            ))?;
        Ok(Some(CachedCatalog {
            fetched_at_ms: catalog.fetched_at_ms,
            entries: rows.into_iter().map(entry_from_row).collect(),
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
        let mut tx = db.transaction().await.map_err(failure::<CatalogError>(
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
                thinking_style: entry.thinking_style.map(|style| style.as_str().to_owned()),
                thinking_levels: serde_json::to_string(&entry.thinking_levels)
                    .unwrap_or_else(|_| "[]".to_owned()),
                input_image: entry.input_image,
                format: entry.format.clone(),
            })
            .exec(&mut tx)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_WRITE),
            ))?;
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
        ModelEntryRow::filter_by_provider_id(provider_id.to_owned())
            .delete()
            .exec(&mut db)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_DROP),
            ))?;
        ModelCatalogRow::filter_by_provider_id(provider_id.to_owned())
            .delete()
            .exec(&mut db)
            .await
            .map_err(failure::<CatalogError>(
                self.database.path(),
                t!(CATALOG_DROP),
            ))?;
        Ok(())
    }
}

fn entry_from_row(row: ModelEntryRow) -> ModelEntry {
    ModelEntry {
        id: row.model_id,
        display_name: row.display_name,
        context_window: row.context_window.map(|value| value as u64),
        output_limit: row.output_limit.map(|value| value as u64),
        thinking_levels: serde_json::from_str(&row.thinking_levels).unwrap_or_default(),
        thinking_style: row.thinking_style.as_deref().and_then(ThinkingStyle::parse),
        input_image: row.input_image,
        format: row.format,
    }
}
