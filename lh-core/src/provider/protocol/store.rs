use std::collections::BTreeMap;

use rust_i18n::t;

use super::{
    orm::{ModelProtocolRow, ProtocolRow},
    types::WireProtocol,
};
use crate::{
    configuration::WriteScope,
    provider::strings::{PROTOCOL_DELETE, PROTOCOL_READ, PROTOCOL_WRITE},
    store::{DatabaseError, LazyDatabase, TimestampMs, failure},
};

#[derive(Debug)]
pub enum ProtocolStoreError {
    Database(DatabaseError),
}

impl From<DatabaseError> for ProtocolStoreError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl std::fmt::Display for ProtocolStoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(source) => write!(formatter, "{source}"),
        }
    }
}

impl std::error::Error for ProtocolStoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelProtocolOverride {
    pub model_ref: String,
    pub protocol: WireProtocol,
    pub scope: WriteScope,
}

#[derive(Clone)]
pub struct ModelProtocolStore {
    project: LazyDatabase,
    user: LazyDatabase,
}

impl ModelProtocolStore {
    pub(crate) fn new(project: LazyDatabase, user: LazyDatabase) -> Self {
        Self { project, user }
    }

    pub async fn resolve(
        &self,
        model_ref: &str,
    ) -> Result<Option<(WireProtocol, WriteScope)>, ProtocolStoreError> {
        if let Some(protocol) = read_one(&self.project, model_ref).await? {
            return Ok(Some((protocol, WriteScope::Project)));
        }
        if let Some(protocol) = read_one(&self.user, model_ref).await? {
            return Ok(Some((protocol, WriteScope::Global)));
        }
        Ok(None)
    }

    pub async fn list(&self) -> Result<Vec<ModelProtocolOverride>, ProtocolStoreError> {
        let mut merged: BTreeMap<String, ModelProtocolOverride> = BTreeMap::new();
        for (model_ref, protocol) in read_all(&self.user).await? {
            merged.insert(
                model_ref.clone(),
                ModelProtocolOverride {
                    model_ref,
                    protocol,
                    scope: WriteScope::Global,
                },
            );
        }
        for (model_ref, protocol) in read_all(&self.project).await? {
            merged.insert(
                model_ref.clone(),
                ModelProtocolOverride {
                    model_ref,
                    protocol,
                    scope: WriteScope::Project,
                },
            );
        }
        Ok(merged.into_values().collect())
    }

    pub async fn set(
        &self,
        scope: WriteScope,
        model_ref: &str,
        protocol: WireProtocol,
        now: TimestampMs,
    ) -> Result<(), ProtocolStoreError> {
        let Some(row_protocol) = ProtocolRow::from_protocol(protocol) else {
            return self.clear(scope, model_ref).await;
        };
        let target = self.target(scope);
        let mut db = target.writable().await?;
        ModelProtocolRow::upsert_by_model_ref(model_ref)
            .protocol(row_protocol)
            .updated_at_ms(now)
            .exec(&mut *db)
            .await
            .map_err(failure::<ProtocolStoreError>(
                target.path(),
                t!(PROTOCOL_WRITE).to_string(),
            ))?;
        Ok(())
    }

    pub async fn clear(
        &self,
        scope: WriteScope,
        model_ref: &str,
    ) -> Result<(), ProtocolStoreError> {
        let target = self.target(scope);
        let Some(mut db) = target.existing().await? else {
            return Ok(());
        };
        ModelProtocolRow::filter_by_model_ref(model_ref)
            .delete()
            .exec(&mut *db)
            .await
            .map_err(failure::<ProtocolStoreError>(
                target.path(),
                t!(PROTOCOL_DELETE).to_string(),
            ))?;
        Ok(())
    }

    fn target(&self, scope: WriteScope) -> &LazyDatabase {
        match scope {
            WriteScope::Project => &self.project,
            WriteScope::Global => &self.user,
        }
    }
}

async fn read_one(
    database: &LazyDatabase,
    model_ref: &str,
) -> Result<Option<WireProtocol>, ProtocolStoreError> {
    let Some(mut db) = database.existing().await? else {
        return Ok(None);
    };
    let rows = ModelProtocolRow::filter_by_model_ref(model_ref)
        .exec(&mut *db)
        .await
        .map_err(failure::<ProtocolStoreError>(
            database.path(),
            t!(PROTOCOL_READ).to_string(),
        ))?;
    Ok(rows
        .into_iter()
        .next()
        .map(|row| row.protocol.to_protocol()))
}

async fn read_all(
    database: &LazyDatabase,
) -> Result<Vec<(String, WireProtocol)>, ProtocolStoreError> {
    let Some(mut db) = database.existing().await? else {
        return Ok(Vec::new());
    };
    let rows =
        ModelProtocolRow::all()
            .exec(&mut *db)
            .await
            .map_err(failure::<ProtocolStoreError>(
                database.path(),
                t!(PROTOCOL_READ).to_string(),
            ))?;
    Ok(rows
        .into_iter()
        .map(|row| (row.model_ref, row.protocol.to_protocol()))
        .collect())
}
