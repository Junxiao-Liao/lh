use std::path::{Path, PathBuf};

use super::SessionId;

#[derive(Clone)]
pub struct SessionDatabase {
    db: toasty::Db,
    path: PathBuf,
    id: SessionId,
}

impl SessionDatabase {
    pub(crate) fn new(db: toasty::Db, path: PathBuf, id: SessionId) -> Self {
        Self { db, path, id }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn id(&self) -> &SessionId {
        &self.id
    }

    pub(crate) fn db(&self) -> toasty::Db {
        self.db.clone()
    }

    pub(crate) fn db_mut(&mut self) -> &mut toasty::Db {
        &mut self.db
    }
}
