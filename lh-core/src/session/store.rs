use std::path::Path;

use rust_i18n::t;

use super::{
    error::SessionError,
    orm::SessionMetadataRow,
    strings::{
        OPERATION_INITIALIZE, OPERATION_READ_METADATA, OPERATION_SET_MODEL, OPERATION_SET_PARENT,
        OPERATION_SET_TITLE,
    },
};
use crate::{
    entry_tree::create_in_tx,
    store::{
        DbSchemaKind, SCHEMA_VERSION, SessionDatabase, SessionId, TimestampMs, begin_write_tx,
        ensure_initial_schema_tables, ensure_schema_version, failure, read_user_version,
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionMetadata {
    pub id: SessionId,
    pub title: Option<String>,
    pub model: Option<String>,
    pub parent: Option<SessionId>,
    pub created_at: TimestampMs,
    pub updated_at: TimestampMs,
}

#[derive(Clone)]
pub(crate) struct Session {
    database: SessionDatabase,
}

impl Session {
    pub(crate) fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub(crate) async fn metadata(&self) -> Result<SessionMetadata, SessionError> {
        let mut db = self.database.db();
        read(&mut db, self.database.id().as_str())
            .await
            .map_err(failure(
                self.database.path(),
                t!(OPERATION_READ_METADATA).to_string(),
            ))
    }

    pub(crate) async fn set_title(
        &self,
        title: &str,
        now: TimestampMs,
    ) -> Result<(), SessionError> {
        if title.is_empty() {
            return Err(SessionError::InvalidTitle);
        }
        let mut db = self.database.db();
        set_title(&mut db, self.database.id().as_str(), title, now)
            .await
            .map_err(failure(
                self.database.path(),
                t!(OPERATION_SET_TITLE).to_string(),
            ))
    }

    pub(crate) async fn set_parent(
        &self,
        parent: &SessionId,
        now: TimestampMs,
    ) -> Result<(), SessionError> {
        let mut db = self.database.db();
        SessionMetadataRow::filter_by_session_id(self.database.id().as_str())
            .update()
            .parent_session_id(Some(parent.as_str().to_owned()))
            .updated_at_ms(now)
            .exec(&mut db)
            .await
            .map_err(failure(
                self.database.path(),
                t!(OPERATION_SET_PARENT).to_string(),
            ))
    }

    pub(crate) async fn set_model(
        &self,
        model: &str,
        now: TimestampMs,
    ) -> Result<(), SessionError> {
        let mut db = self.database.db();
        set_model(&mut db, self.database.id().as_str(), model, now)
            .await
            .map_err(failure(
                self.database.path(),
                t!(OPERATION_SET_MODEL).to_string(),
            ))
    }
}

pub(crate) async fn initialize(
    db: &mut toasty::Db,
    path: &Path,
    id: &SessionId,
    now: TimestampMs,
) -> Result<(), SessionError> {
    let operation = t!(OPERATION_INITIALIZE).to_string();
    let version = read_user_version(db, path, &operation).await?;
    if version > SCHEMA_VERSION {
        return Err(crate::store::DatabaseError::UnsupportedSchemaVersion {
            path: path.to_path_buf(),
            found: version,
            supported: SCHEMA_VERSION,
        }
        .into());
    }
    if version == 0 {
        ensure_initial_schema_tables(db, path, &operation).await?;
        let mut tx = begin_write_tx(db)
            .await
            .map_err(failure::<SessionError>(path, operation.clone()))?;
        let result = async {
            let existing = SessionMetadataRow::all().exec(&mut tx).await?;
            if existing.is_empty() {
                toasty::create!(SessionMetadataRow {
                    session_id: id.as_str(),
                    parent_session_id: None,
                    created_at_ms: now,
                    updated_at_ms: now,
                })
                .exec(&mut tx)
                .await?;
                create_in_tx(&mut tx, id, now).await?;
            }
            toasty::sql::query(format!("PRAGMA user_version = {SCHEMA_VERSION}"))
                .exec(&mut tx)
                .await?;
            Ok::<(), toasty::Error>(())
        }
        .await;
        if let Err(error) = result {
            let _ = tx.rollback().await;
            return Err(failure::<SessionError>(path, operation)(error));
        }
        tx.commit()
            .await
            .map_err(failure::<SessionError>(path, operation))?;
        return Ok(());
    }
    ensure_schema_version(db, path, &operation, DbSchemaKind::Session).await?;
    let rows = SessionMetadataRow::all()
        .exec(db)
        .await
        .map_err(failure::<SessionError>(path, operation))?;
    let Some(row) = rows.into_iter().next() else {
        return Err(SessionError::UnexpectedSchema {
            path: path.to_path_buf(),
        });
    };
    if row.session_id != id.as_str() {
        return Err(SessionError::SessionMismatch {
            path: path.to_path_buf(),
            expected: id.as_str().into(),
            found: row.session_id,
        });
    }
    Ok(())
}

async fn read(db: &mut toasty::Db, id: &str) -> toasty::Result<SessionMetadata> {
    let row = SessionMetadataRow::get_by_session_id(db, id).await?;
    Ok(row.into())
}

async fn set_title(
    db: &mut toasty::Db,
    id: &str,
    title: &str,
    now: TimestampMs,
) -> toasty::Result<()> {
    SessionMetadataRow::filter_by_session_id(id)
        .update()
        .title(Some(title.to_owned()))
        .updated_at_ms(now)
        .exec(db)
        .await?;
    Ok(())
}

async fn set_model(
    db: &mut toasty::Db,
    id: &str,
    model: &str,
    now: TimestampMs,
) -> toasty::Result<()> {
    SessionMetadataRow::filter_by_session_id(id)
        .update()
        .model(Some(model.to_owned()))
        .updated_at_ms(now)
        .exec(db)
        .await?;
    Ok(())
}

impl From<SessionMetadataRow> for SessionMetadata {
    fn from(row: SessionMetadataRow) -> Self {
        Self {
            id: SessionId::trusted(row.session_id),
            title: row.title,
            model: row.model,
            parent: row.parent_session_id.map(SessionId::trusted),
            created_at: row.created_at_ms,
            updated_at: row.updated_at_ms,
        }
    }
}
