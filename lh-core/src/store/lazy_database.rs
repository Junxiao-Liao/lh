use std::path::{Path, PathBuf};

use super::lease::{DatabaseLease, DbKind, LeaseManager};
use super::DatabaseError;

#[derive(Clone)]
pub(crate) struct LazyDatabase {
    manager: LeaseManager,
}

impl LazyDatabase {
    pub(crate) fn new(path: PathBuf, models: toasty::ModelSet) -> Self {
        Self {
            manager: LeaseManager::new(path, DbKind::Config, models),
        }
    }

    pub(crate) fn with_kind(path: PathBuf, kind: DbKind, models: toasty::ModelSet) -> Self {
        Self {
            manager: LeaseManager::new(path, kind, models),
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

}
