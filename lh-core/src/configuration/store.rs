use rust_i18n::t;

use super::{
    error::ConfigurationError,
    orm::ConfigurationRow,
    strings::{OPERATION_READ, OPERATION_RESET, OPERATION_WRITE},
    types::WriteScope,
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

    pub(crate) fn scope(&self) -> WriteScope {
        self.scope
    }

    pub(crate) async fn rows(&self) -> Result<Vec<(String, String)>, ConfigurationError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(ConfigurationError::Database)?
        else {
            return Ok(Vec::new());
        };
        let rows = ConfigurationRow::all()
            .exec(&mut *db)
            .await
            .map_err(failure::<ConfigurationError>(
                self.database.path(),
                t!(OPERATION_READ),
            ))?;
        Ok(rows.into_iter().map(|row| (row.key, row.value)).collect())
    }

    pub(crate) async fn set(
        &self,
        key: &str,
        value: &str,
        now: TimestampMs,
    ) -> Result<(), ConfigurationError> {
        let mut db = self
            .database
            .writable()
            .await
            .map_err(ConfigurationError::Database)?;
        ConfigurationRow::upsert_by_key(key)
            .value(value)
            .updated_at_ms(now)
            .exec(&mut *db)
            .await
            .map_err(failure::<ConfigurationError>(
                self.database.path(),
                t!(OPERATION_WRITE),
            ))?;
        Ok(())
    }

    pub(crate) async fn reset(&self, key: &str) -> Result<(), ConfigurationError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(ConfigurationError::Database)?
        else {
            return Ok(());
        };
        ConfigurationRow::filter_by_key(key)
            .delete()
            .exec(&mut *db)
            .await
            .map_err(failure::<ConfigurationError>(
                self.database.path(),
                t!(OPERATION_RESET),
            ))?;
        Ok(())
    }
}
