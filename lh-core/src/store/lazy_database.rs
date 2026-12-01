use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rust_i18n::t;
use tokio::sync::OnceCell;

use super::strings::{OPERATION_INITIALIZE_DATABASE, OPERATION_OPEN_DATABASE};
use super::{DatabaseError, connect_with, failure};

#[derive(Clone)]
pub(crate) struct LazyDatabase {
    path: PathBuf,
    models: toasty::ModelSet,
    db: Arc<OnceCell<toasty::Db>>,
    migrate_model_entry_format: bool,
}

impl LazyDatabase {
    pub(crate) fn new(
        path: PathBuf,
        models: toasty::ModelSet,
        migrate_model_entry_format: bool,
    ) -> Self {
        Self {
            path,
            models,
            db: Arc::new(OnceCell::new()),
            migrate_model_entry_format,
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
        let creating = !self.path.exists();
        if creating {
            create_parent(&self.path)?;
        }
        let mut db = connect_with(&self.path, self.models.clone(), t!(OPERATION_OPEN_DATABASE)).await?;
        if creating {
            db.push_schema().await.map_err(failure::<DatabaseError>(
                &self.path,
                t!(OPERATION_INITIALIZE_DATABASE),
            ))?;
        } else if self.migrate_model_entry_format {
            ensure_model_entry_format_column(&mut db, &self.path).await?;
        }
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

async fn ensure_model_entry_format_column(
    db: &mut toasty::Db,
    path: &Path,
) -> Result<(), DatabaseError> {
    let rows = toasty::sql::query("PRAGMA table_info(model_entry)")
        .exec(db)
        .await
        .map_err(failure::<DatabaseError>(
            path,
            t!(OPERATION_INITIALIZE_DATABASE),
        ))?;
    if rows.is_empty() {
        return Ok(());
    }
    let has_format = rows.iter().any(|row| {
        row.as_record().is_some_and(|record| {
            matches!(
                record.fields.get(1),
                Some(toasty::stmt::Value::String(name)) if name == "format"
            )
        })
    });
    if has_format {
        return Ok(());
    }
    toasty::sql::statement("ALTER TABLE model_entry ADD COLUMN format TEXT")
        .exec(db)
        .await
        .map_err(failure::<DatabaseError>(
            path,
            t!(OPERATION_INITIALIZE_DATABASE),
        ))?;
    Ok(())
}
