use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::SessionId;

pub(crate) struct SessionDatabaseShared {
    db: toasty::Db,
}

impl SessionDatabaseShared {
    pub(crate) fn new(db: toasty::Db) -> Self {
        Self { db }
    }

    pub(crate) fn db(&self) -> &toasty::Db {
        &self.db
    }
}

#[derive(Clone)]
pub struct SessionDatabase {
    pub(crate) shared: Arc<SessionDatabaseShared>,
    path: PathBuf,
    id: SessionId,
}

impl SessionDatabase {
    pub(crate) fn new(shared: Arc<SessionDatabaseShared>, path: PathBuf, id: SessionId) -> Self {
        Self { shared, path, id }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn id(&self) -> &SessionId {
        &self.id
    }

    pub(crate) fn db(&self) -> toasty::Db {
        self.shared.db().clone()
    }
}
