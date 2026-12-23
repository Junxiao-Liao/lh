use std::{borrow::Cow, path::Path, sync::Arc, time::Duration};

use rust_i18n::t;
use toasty_core::{
    Schema,
    driver::{
        Capability, ConnectContext, Connection, Driver, ExecResponse,
        operation::{Operation, RawSql, RawSqlRet},
    },
    schema::{
        Builder as SchemaBuilder,
        db::{AppliedMigration, Migration},
        diff,
    },
};

use super::{DatabaseError, strings::OPERATION_OPEN};

pub(crate) const SQLITE_JOURNAL_SIZE_LIMIT_BYTES: i64 = 8 * 1024 * 1024;
pub(crate) const SQLITE_WAL_AUTOCHECKPOINT_PAGES: i64 = 1000;
pub(crate) const SQLITE_INCREMENTAL_VACUUM_PAGES: i64 = 200;

#[derive(Debug)]
struct PragmaTurso {
    inner: toasty_driver_turso::Turso,
    _access_lock: Option<crate::store::lease::AccessLockGuard>,
    _drop_signal: std::sync::Arc<crate::store::lease::DriverDropSignal>,
}

impl PragmaTurso {
    fn file(
        path: &Path,
        access_lock: Option<crate::store::lease::AccessLockGuard>,
        drop_signal: std::sync::Arc<crate::store::lease::DriverDropSignal>,
    ) -> Self {
        Self {
            inner: toasty_driver_turso::Turso::file(path)
                .experimental_multiprocess_wal(!cfg!(windows)),
            _access_lock: access_lock,
            _drop_signal: drop_signal,
        }
    }
}

#[async_trait::async_trait]
impl Driver for PragmaTurso {
    fn url(&self) -> Cow<'_, str> {
        self.inner.url()
    }

    fn capability(&self) -> &'static Capability {
        self.inner.capability()
    }

    async fn connect(&self, cx: &ConnectContext) -> toasty_core::Result<Box<dyn Connection>> {
        let inner = self.inner.connect(cx).await?;
        let mut connection = PragmaConnection {
            inner,
            schema: pragma_schema(self.inner.capability())?,
        };
        connection.apply_pragmas().await?;
        Ok(Box::new(connection))
    }

    fn max_connections(&self) -> Option<usize> {
        self.inner.max_connections()
    }

    fn generate_migration(&self, schema_diff: &diff::Schema<'_>) -> Migration {
        self.inner.generate_migration(schema_diff)
    }

    async fn reset_db(&self) -> toasty_core::Result<()> {
        self.inner.reset_db().await
    }
}

#[derive(Debug)]
struct PragmaConnection {
    inner: Box<dyn Connection>,
    schema: Arc<Schema>,
}

impl PragmaConnection {
    async fn apply_pragmas(&mut self) -> toasty_core::Result<()> {
        for statement in [
            "PRAGMA busy_timeout = 5000",
            "PRAGMA journal_mode = WAL",
            "PRAGMA synchronous = NORMAL",
        ] {
            self.inner.exec(&self.schema, raw_query(statement)).await?;
        }
        let journal_limit =
            format!("PRAGMA journal_size_limit = {SQLITE_JOURNAL_SIZE_LIMIT_BYTES}");
        let autocheckpoint =
            format!("PRAGMA wal_autocheckpoint = {SQLITE_WAL_AUTOCHECKPOINT_PAGES}");
        for statement in [journal_limit.as_str(), autocheckpoint.as_str()] {
            let _ = self.inner.exec(&self.schema, raw_query(statement)).await;
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl Connection for PragmaConnection {
    async fn exec(
        &mut self,
        schema: &Arc<Schema>,
        plan: Operation,
    ) -> toasty_core::Result<ExecResponse> {
        self.inner.exec(schema, plan).await
    }

    fn is_valid(&self) -> bool {
        self.inner.is_valid()
    }

    async fn ping(&mut self) -> toasty_core::Result<()> {
        self.inner.ping().await
    }

    async fn push_schema(&mut self, schema: &Schema) -> toasty_core::Result<()> {
        self.inner.push_schema(schema).await
    }

    async fn applied_migrations(&mut self) -> toasty_core::Result<Vec<AppliedMigration>> {
        self.inner.applied_migrations().await
    }

    async fn apply_migration(
        &mut self,
        id: u64,
        name: &str,
        migration: &Migration,
    ) -> toasty_core::Result<()> {
        self.inner.apply_migration(id, name, migration).await
    }
}

fn raw_query(sql: &str) -> Operation {
    RawSql {
        sql: sql.to_owned(),
        params: Vec::new(),
        ret: RawSqlRet::Infer,
    }
    .into()
}

fn pragma_schema(capability: &Capability) -> toasty_core::Result<Arc<Schema>> {
    let app = toasty_core::schema::app::Schema {
        models: Default::default(),
    };
    Ok(Arc::new(SchemaBuilder::new().build(app, capability)?))
}

pub(crate) async fn connect(
    path: &Path,
    models: toasty::ModelSet,
) -> Result<toasty::Db, DatabaseError> {
    connect_with(path, models, t!(OPERATION_OPEN)).await
}

async fn connect_with(
    path: &Path,
    models: toasty::ModelSet,
    operation: impl Into<String>,
) -> Result<toasty::Db, DatabaseError> {
    create_parent(path)?;
    let operation = operation.into();
    let mut attempt = 0u32;
    loop {
        let result: Result<toasty::Db, toasty::Error> = async {
            let mut db = toasty::Db::builder()
                .models(models.clone())
                .build(PragmaTurso::file(
                    path,
                    None,
                    crate::store::lease::DriverDropSignal::new(),
                ))
                .await?;
            toasty::sql::query("SELECT 1").exec(&mut db).await?;
            Ok(db)
        }
        .await;
        match result {
            Ok(db) => return Ok(db),
            Err(error) if transient_connect_error(&error) && attempt < 20 => {
                attempt += 1;
                tokio::time::sleep(retry_delay(attempt)).await;
            }
            Err(error) => return Err(failure::<DatabaseError>(path, operation.clone())(error)),
        }
    }
}

pub(crate) async fn open_database(
    path: &Path,
    models: toasty::ModelSet,
    access_lock: Option<crate::store::lease::AccessLockGuard>,
    drop_signal: std::sync::Arc<crate::store::lease::DriverDropSignal>,
    initialize_schema: bool,
    schema_kind: crate::store::DbSchemaKind,
) -> Result<toasty::Db, DatabaseError> {
    let operation = t!(OPERATION_OPEN).to_string();
    let initialization_guard = if initialize_schema {
        create_parent(path)?;
        Some(initialization_lock(path)?)
    } else {
        None
    };
    let result: Result<toasty::Db, toasty::Error> = async {
        let mut db = toasty::Db::builder()
            .models(models.clone())
            .build(PragmaTurso::file(path, access_lock, drop_signal))
            .await?;
        if initialize_schema {
            toasty::sql::query("PRAGMA journal_mode = WAL")
                .exec(&mut db)
                .await?;
        }
        toasty::sql::query("SELECT 1").exec(&mut db).await?;
        Ok(db)
    }
    .await;
    let mut db = result.map_err(failure::<DatabaseError>(path, operation.clone()))?;
    if initialization_guard.is_some() {
        crate::store::schema_version::ensure_schema_version(&mut db, path, &operation, schema_kind)
            .await?;
    }
    drop(initialization_guard);
    Ok(db)
}

fn create_parent(path: &Path) -> Result<(), DatabaseError> {
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    std::fs::create_dir_all(parent).map_err(|source| DatabaseError::CreateDirectory {
        path: parent.to_path_buf(),
        source,
    })
}

struct InitLockGuard {
    file: Option<std::fs::File>,
    path: std::path::PathBuf,
}

impl Drop for InitLockGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        if let Some(file) = self.file.take() {
            let _ = file.unlock();
        }
    }
}

fn initialization_lock(path: &Path) -> Result<InitLockGuard, DatabaseError> {
    use fs4::fs_std::FileExt;
    let mut lock_name = path.as_os_str().to_os_string();
    lock_name.push(".init.lock");
    let lock_path = std::path::PathBuf::from(lock_name);
    let file = std::fs::OpenOptions::new()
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
            path: lock_path.clone(),
            source,
        })?;
    Ok(InitLockGuard {
        file: Some(file),
        path: lock_path,
    })
}

pub(crate) async fn connect_existing_raw(path: &Path) -> Option<toasty::Db> {
    if !path.is_file() {
        return None;
    }
    toasty::Db::builder()
        .models(toasty::ModelSet::new())
        .build(PragmaTurso::file(
            path,
            None,
            crate::store::lease::DriverDropSignal::new(),
        ))
        .await
        .ok()
}

pub(crate) async fn checkpoint_wal_truncate(db: &mut toasty::Db) {
    let _ = toasty::sql::query("PRAGMA wal_checkpoint(TRUNCATE)")
        .exec(db)
        .await;
}

pub(crate) async fn incremental_vacuum(db: &mut toasty::Db, pages: i64) {
    let _ = toasty::sql::query(format!("PRAGMA incremental_vacuum({pages})"))
        .exec(db)
        .await;
}

fn transient_connect_error(error: &toasty::Error) -> bool {
    if error.is_serialization_failure() || error.is_connection_lost() {
        return true;
    }
    let message = error.to_string().to_ascii_lowercase();
    ["lock", "busy", "snapshot", "shared wal coordination"]
        .iter()
        .any(|part| message.contains(part))
}

fn retry_delay(attempt: u32) -> Duration {
    let jitter = u64::from(rand::random::<u8>() % 17);
    Duration::from_millis(u64::from(attempt.min(8)) * 15 + jitter)
}

pub(crate) async fn begin_write_tx<'a>(
    db: &'a mut toasty::Db,
) -> toasty::Result<toasty::Transaction<'a>> {
    db.transaction_builder()
        .mode(toasty_core::driver::operation::TransactionMode::Immediate)
        .begin()
        .await
}

pub(crate) fn failure<E: From<DatabaseError>>(
    path: &Path,
    operation: impl Into<String>,
) -> impl Fn(toasty::Error) -> E {
    let path = path.to_path_buf();
    let operation = operation.into();
    move |source| {
        E::from(DatabaseError::Database {
            path: path.clone(),
            operation: operation.clone(),
            source,
        })
    }
}
