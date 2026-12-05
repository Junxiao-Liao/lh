use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rust_i18n::t;
use tokio::sync::OnceCell;

use super::strings::{OPERATION_INITIALIZE_DATABASE, OPERATION_OPEN_DATABASE};
use super::{DatabaseError, connect_with, ensure_schema_version};

#[derive(Clone)]
pub(crate) struct LazyDatabase {
    path: PathBuf,
    models: toasty::ModelSet,
    db: Arc<OnceCell<toasty::Db>>,
}

impl LazyDatabase {
    pub(crate) fn new(path: PathBuf, models: toasty::ModelSet) -> Self {
        Self {
            path,
            models,
            db: Arc::new(OnceCell::new()),
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) async fn existing(&self) -> Result<Option<toasty::Db>, DatabaseError> {
        if !self.path.exists() {
            return Ok(None);
        }
        self.open().await.map(Some)
    }

    pub(crate) async fn writable(&self) -> Result<toasty::Db, DatabaseError> {
        self.open().await
    }

    async fn open(&self) -> Result<toasty::Db, DatabaseError> {
        self.db.get_or_try_init(|| self.initialize()).await.cloned()
    }

    async fn initialize(&self) -> Result<toasty::Db, DatabaseError> {
        if !self.path.exists() {
            create_parent(&self.path)?;
        }
        let mut db =
            connect_with(&self.path, self.models.clone(), t!(OPERATION_OPEN_DATABASE)).await?;
        let init_op = t!(OPERATION_INITIALIZE_DATABASE).to_string();
        ensure_schema_version(&mut db, &self.path, &init_op).await?;
        Ok(db)
    }
}

fn create_parent(path: &Path) -> Result<(), DatabaseError> {
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    fs::create_dir_all(parent).map_err(|source| DatabaseError::CreateDirectory {
        path: parent.to_path_buf(),
        source,
    })
}
