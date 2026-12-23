use std::path::{Path, PathBuf};

use super::lease::{DatabaseLease, DbKind, LeaseManager};
use super::{DatabaseError, DbSchemaKind};

#[derive(Clone)]
pub(crate) struct LazyDatabase {
    manager: LeaseManager,
}

impl LazyDatabase {
    pub(crate) fn new(path: PathBuf, schema_kind: DbSchemaKind, models: toasty::ModelSet) -> Self {
        Self {
            manager: LeaseManager::new(path, DbKind::Config, schema_kind, models),
        }
    }

    pub(crate) fn with_kind(
        path: PathBuf,
        kind: DbKind,
        schema_kind: DbSchemaKind,
        models: toasty::ModelSet,
    ) -> Self {
        Self {
            manager: LeaseManager::new(path, kind, schema_kind, models),
        }
    }

    pub(crate) fn path(&self) -> &Path {
        self.manager.path()
    }

    pub(crate) async fn existing(&self) -> Result<Option<DatabaseLease>, DatabaseError> {
        if !self.manager.path().exists() {
            return Ok(None);
        }
        self.writable().await.map(Some)
    }

    pub(crate) async fn writable(&self) -> Result<DatabaseLease, DatabaseError> {
        self.manager.acquire("database_write").await
    }

    pub(crate) async fn checkpoint_if_open(&self) {
        self.manager.checkpoint_if_open().await;
    }
}
