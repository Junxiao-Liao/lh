use std::fs;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fs4::fs_std::FileExt;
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
        let _initialization_lock = initialization_lock(&self.path)?;
        let mut attempt = 0u32;
        loop {
            let result = async {
                let mut db =
                    connect_with(&self.path, self.models.clone(), t!(OPERATION_OPEN_DATABASE))
                        .await?;
                let init_op = t!(OPERATION_INITIALIZE_DATABASE).to_string();
                ensure_schema_version(&mut db, &self.path, &init_op).await?;
                Ok(db)
            }
            .await;
            match result {
                Ok(db) => return Ok(db),
                Err(error) if transient_initialize_error(&error) && attempt < 12 => {
                    attempt += 1;
                    tokio::time::sleep(std::time::Duration::from_millis(
                        20 * u64::from(attempt) + u64::from(rand::random::<u8>() % 13),
                    ))
                    .await;
                }
                Err(error) => return Err(error),
            }
        }
    }
}

fn initialization_lock(path: &Path) -> Result<fs::File, DatabaseError> {
    let mut lock_name = path.as_os_str().to_os_string();
    lock_name.push(".init.lock");
    let lock_path = PathBuf::from(lock_name);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|source| DatabaseError::Lock {
            path: lock_path.clone(),
            source,
        })?;
    file.lock_exclusive()
        .map_err(|source| DatabaseError::Lock {
            path: lock_path,
            source,
        })?;
    Ok(file)
}

fn transient_initialize_error(error: &DatabaseError) -> bool {
    let DatabaseError::Database { source, .. } = error else {
        return false;
    };
    if source.is_serialization_failure() || source.is_connection_lost() {
        return true;
    }
    let message = source.to_string().to_ascii_lowercase();
    ["lock", "busy", "snapshot", "already exists"]
        .iter()
        .any(|part| message.contains(part))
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
