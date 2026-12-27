use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError, Weak},
};

use super::{
    DatabaseError, DbSchemaKind,
    connect::{checkpoint_wal_truncate, open_database},
};

#[derive(Clone)]
pub(crate) struct LazyDatabase {
    shared: Arc<SharedDatabase>,
}

struct SharedDatabase {
    path: PathBuf,
    schema_kind: DbSchemaKind,
    models: toasty::ModelSet,
    open: tokio::sync::OnceCell<toasty::Db>,
}

type DatabasesByPath = HashMap<PathBuf, Weak<SharedDatabase>>;

fn databases_of_this_process() -> &'static Mutex<DatabasesByPath> {
    static DATABASES: OnceLock<Mutex<DatabasesByPath>> = OnceLock::new();
    DATABASES.get_or_init(Mutex::default)
}

impl LazyDatabase {
    pub(crate) fn new(path: PathBuf, schema_kind: DbSchemaKind, models: toasty::ModelSet) -> Self {
        let key = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        let mut databases = databases_of_this_process()
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(shared) = databases.get(&key).and_then(Weak::upgrade) {
            return Self { shared };
        }
        let shared = Arc::new(SharedDatabase {
            path,
            schema_kind,
            models,
            open: tokio::sync::OnceCell::new(),
        });
        databases.insert(key, Arc::downgrade(&shared));
        Self { shared }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.shared.path
    }

    pub(crate) async fn existing(&self) -> Result<Option<toasty::Db>, DatabaseError> {
        if !self.path().exists() {
            return Ok(None);
        }
        self.writable().await.map(Some)
    }

    pub(crate) async fn writable(&self) -> Result<toasty::Db, DatabaseError> {
        let shared = &self.shared;
        let open = || {
            Box::pin(open_database(
                &shared.path,
                shared.models.clone(),
                shared.schema_kind,
            ))
        };
        shared.open.get_or_try_init(open).await.cloned()
    }

    pub(crate) async fn checkpoint_if_open(&self) {
        if let Some(mut db) = self.shared.open.get().cloned() {
            checkpoint_wal_truncate(&mut db).await;
        }
    }
}
