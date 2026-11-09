use rust_i18n::t;

use super::{
    error::ConfigurationError,
    key::ConfigurationKey,
    orm::ConfigurationRow,
    strings::{OPERATION_READ, OPERATION_RESET, OPERATION_WRITE},
    types::{ConfigurationEntry, WriteScope},
    value::ConfigurationValue,
};
use crate::store::{LazyDatabase, TimestampMs, failure};

pub(crate) struct ConfigurationStore {
    scope: WriteScope,
    database: LazyDatabase,
}

impl ConfigurationStore {
    pub(crate) fn new(scope: WriteScope, database: LazyDatabase) -> Self {
        Self { scope, database }
    }

    pub(crate) async fn rows(&self) -> Result<Vec<ConfigurationEntry>, ConfigurationError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(ConfigurationError::Database)?
        else {
            return Ok(Vec::new());
        };
        let rows = ConfigurationRow::all()
            .exec(&mut db)
            .await
            .map_err(failure::<ConfigurationError>(
                self.database.path(),
                t!(OPERATION_READ),
            ))?;
        rows.into_iter().map(|row| self.entry(row)).collect()
    }

    pub(crate) async fn set(
        &self,
        key: ConfigurationKey,
        value: &ConfigurationValue,
        now: TimestampMs,
    ) -> Result<(), ConfigurationError> {
        let mut db = self
            .database
            .writable()
            .await
            .map_err(ConfigurationError::Database)?;
        ConfigurationRow::upsert_by_key(key.as_str())
            .value(value.to_text())
            .updated_at_ms(now)
            .exec(&mut db)
            .await
            .map_err(failure::<ConfigurationError>(
                self.database.path(),
                t!(OPERATION_WRITE),
            ))?;
        Ok(())
    }

    pub(crate) async fn reset(&self, key: ConfigurationKey) -> Result<(), ConfigurationError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(ConfigurationError::Database)?
        else {
            return Ok(());
        };
        ConfigurationRow::filter_by_key(key.as_str())
            .delete()
            .exec(&mut db)
            .await
            .map_err(failure::<ConfigurationError>(
                self.database.path(),
                t!(OPERATION_RESET),
            ))?;
        Ok(())
    }

    fn entry(&self, row: ConfigurationRow) -> Result<ConfigurationEntry, ConfigurationError> {
        let key = ConfigurationKey::parse(&row.key).map_err(|_| {
            ConfigurationError::UnknownStoredKey {
                scope: self.scope,
                key: row.key.clone(),
            }
        })?;
        let value =
            key.parse_value(&row.value)
                .map_err(|_| ConfigurationError::InvalidStoredValue {
                    scope: self.scope,
                    key,
                })?;
        Ok(ConfigurationEntry { key, value })
    }
}
