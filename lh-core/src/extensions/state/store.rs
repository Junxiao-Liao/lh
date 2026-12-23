use std::collections::BTreeMap;

use rust_i18n::t;

use super::orm::{ExtensionActivationSourceRow, ExtensionStateRow};
use crate::{
    configuration::WriteScope,
    extensions::strings::{STATE_DELETE, STATE_READ, STATE_WRITE},
    store::{DatabaseError, LazyDatabase, TimestampMs, failure},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionActivationSource {
    Official,
    User,
    Project,
}

impl ExtensionActivationSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Official => "official",
            Self::User => "user",
            Self::Project => "project",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "official" => Some(Self::Official),
            "user" => Some(Self::User),
            "project" => Some(Self::Project),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionStateRecord {
    pub ext_name: String,
    pub enabled: bool,
    pub source_kind: ExtensionActivationSource,
    pub scope: WriteScope,
    pub updated_at_ms: TimestampMs,
}

#[derive(Debug)]
pub enum ExtensionStateError {
    Database(DatabaseError),
}

impl From<DatabaseError> for ExtensionStateError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl std::fmt::Display for ExtensionStateError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(source) => write!(formatter, "{source}"),
        }
    }
}

impl std::error::Error for ExtensionStateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
        }
    }
}

#[derive(Clone)]
pub struct ExtensionStateStore {
    project: LazyDatabase,
    user: LazyDatabase,
}

impl ExtensionStateStore {
    pub(crate) fn new(project: LazyDatabase, user: LazyDatabase) -> Self {
        Self { project, user }
    }

    pub async fn resolve(
        &self,
        ext_name: &str,
    ) -> Result<Option<ExtensionStateRecord>, ExtensionStateError> {
        if let Some(record) = read_one(&self.project, WriteScope::Project, ext_name).await? {
            return Ok(Some(record));
        }
        read_one(&self.user, WriteScope::Global, ext_name).await
    }

    pub async fn list(&self) -> Result<Vec<ExtensionStateRecord>, ExtensionStateError> {
        Ok(self.list_map().await?.into_values().collect())
    }

    pub async fn list_map(
        &self,
    ) -> Result<BTreeMap<String, ExtensionStateRecord>, ExtensionStateError> {
        let mut merged = BTreeMap::new();
        for record in read_all(&self.user, WriteScope::Global).await? {
            merged.insert(record.ext_name.clone(), record);
        }
        for record in read_all(&self.project, WriteScope::Project).await? {
            merged.insert(record.ext_name.clone(), record);
        }
        Ok(merged)
    }

    pub async fn set(
        &self,
        scope: WriteScope,
        ext_name: &str,
        enabled: bool,
        source_kind: ExtensionActivationSource,
        now: TimestampMs,
    ) -> Result<(), ExtensionStateError> {
        let target = self.target(scope);
        let mut db = target.writable().await?;
        ExtensionStateRow::upsert_by_ext_name(ext_name.to_owned())
            .enabled(enabled)
            .source_kind(ExtensionActivationSourceRow::from(source_kind))
            .updated_at_ms(now)
            .exec(&mut *db)
            .await
            .map_err(failure::<ExtensionStateError>(
                target.path(),
                t!(STATE_WRITE).to_string(),
            ))?;
        Ok(())
    }

    pub async fn clear(
        &self,
        scope: WriteScope,
        ext_name: &str,
    ) -> Result<(), ExtensionStateError> {
        let target = self.target(scope);
        let Some(mut db) = target.existing().await? else {
            return Ok(());
        };
        ExtensionStateRow::filter_by_ext_name(ext_name.to_owned())
            .delete()
            .exec(&mut *db)
            .await
            .map_err(failure::<ExtensionStateError>(
                target.path(),
                t!(STATE_DELETE).to_string(),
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
    scope: WriteScope,
    ext_name: &str,
) -> Result<Option<ExtensionStateRecord>, ExtensionStateError> {
    let Some(mut db) = database.existing().await? else {
        return Ok(None);
    };
    let rows = ExtensionStateRow::filter_by_ext_name(ext_name.to_owned())
        .exec(&mut *db)
        .await
        .map_err(failure::<ExtensionStateError>(
            database.path(),
            t!(STATE_READ).to_string(),
        ))?;
    Ok(rows.into_iter().next().map(|row| ExtensionStateRecord {
        ext_name: row.ext_name,
        enabled: row.enabled,
        source_kind: row.source_kind.into(),
        scope,
        updated_at_ms: row.updated_at_ms,
    }))
}

async fn read_all(
    database: &LazyDatabase,
    scope: WriteScope,
) -> Result<Vec<ExtensionStateRecord>, ExtensionStateError> {
    let Some(mut db) = database.existing().await? else {
        return Ok(Vec::new());
    };
    let rows = ExtensionStateRow::all()
        .exec(&mut *db)
        .await
        .map_err(failure::<ExtensionStateError>(
            database.path(),
            t!(STATE_READ).to_string(),
        ))?;
    Ok(rows
        .into_iter()
        .map(|row| ExtensionStateRecord {
            ext_name: row.ext_name,
            enabled: row.enabled,
            source_kind: row.source_kind.into(),
            scope,
            updated_at_ms: row.updated_at_ms,
        })
        .collect())
}
