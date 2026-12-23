use rust_i18n::t;

use super::{
    orm::ExtensionTrustRow,
    strings::{TRUST_LIST, TRUST_RECORD, TRUST_REVOKE},
};
use crate::store::{DatabaseError, LazyDatabase, TimestampMs, begin_write_tx, failure};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustRecord {
    pub name: String,
    pub source_hash: String,
    pub trusted_at_ms: TimestampMs,
}

#[derive(Clone)]
pub struct TrustStore {
    database: LazyDatabase,
}

#[derive(Debug)]
pub enum TrustError {
    Database(DatabaseError),
}

impl From<DatabaseError> for TrustError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl std::fmt::Display for TrustError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(source) => write!(formatter, "{source}"),
        }
    }
}

impl std::error::Error for TrustError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
        }
    }
}

impl TrustStore {
    pub(crate) fn new(database: LazyDatabase) -> Self {
        Self { database }
    }

    pub async fn is_trusted(&self, name: &str, source_hash: &str) -> Result<bool, TrustError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(TrustError::Database)?
        else {
            return Ok(false);
        };
        let rows = ExtensionTrustRow::filter_by_extension_name(name.to_owned())
            .exec(&mut *db)
            .await
            .map_err(failure::<TrustError>(self.database.path(), t!(TRUST_LIST)))?;
        Ok(rows.iter().any(|row| row.source_hash == source_hash))
    }

    pub async fn trust(
        &self,
        name: &str,
        source_hash: &str,
        now: TimestampMs,
    ) -> Result<(), TrustError> {
        let mut db = self
            .database
            .writable()
            .await
            .map_err(TrustError::Database)?;
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<TrustError>(
                self.database.path(),
                t!(TRUST_RECORD),
            ))?;
        ExtensionTrustRow::filter_by_extension_name(name.to_owned())
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failure::<TrustError>(
                self.database.path(),
                t!(TRUST_RECORD),
            ))?;
        toasty::create!(ExtensionTrustRow {
            extension_name: name.to_owned(),
            source_hash: source_hash.to_owned(),
            trusted_at_ms: now,
        })
        .exec(&mut tx)
        .await
        .map_err(failure::<TrustError>(
            self.database.path(),
            t!(TRUST_RECORD),
        ))?;
        tx.commit().await.map_err(failure::<TrustError>(
            self.database.path(),
            t!(TRUST_RECORD),
        ))?;
        Ok(())
    }

    pub async fn list(&self) -> Result<Vec<TrustRecord>, TrustError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(TrustError::Database)?
        else {
            return Ok(Vec::new());
        };
        let rows = ExtensionTrustRow::all()
            .order_by(ExtensionTrustRow::fields().extension_name().asc())
            .exec(&mut *db)
            .await
            .map_err(failure::<TrustError>(self.database.path(), t!(TRUST_LIST)))?;
        Ok(rows
            .into_iter()
            .map(|row| TrustRecord {
                name: row.extension_name,
                source_hash: row.source_hash,
                trusted_at_ms: row.trusted_at_ms,
            })
            .collect())
    }

    pub async fn revoke(&self, name: &str) -> Result<bool, TrustError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(TrustError::Database)?
        else {
            return Ok(false);
        };
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<TrustError>(
                self.database.path(),
                t!(TRUST_REVOKE),
            ))?;
        let existing = ExtensionTrustRow::filter_by_extension_name(name.to_owned())
            .exec(&mut tx)
            .await
            .map_err(failure::<TrustError>(
                self.database.path(),
                t!(TRUST_REVOKE),
            ))?;
        if existing.is_empty() {
            tx.commit().await.map_err(failure::<TrustError>(
                self.database.path(),
                t!(TRUST_REVOKE),
            ))?;
            return Ok(false);
        }
        ExtensionTrustRow::filter_by_extension_name(name.to_owned())
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failure::<TrustError>(
                self.database.path(),
                t!(TRUST_REVOKE),
            ))?;
        tx.commit().await.map_err(failure::<TrustError>(
            self.database.path(),
            t!(TRUST_REVOKE),
        ))?;
        Ok(true)
    }
}
