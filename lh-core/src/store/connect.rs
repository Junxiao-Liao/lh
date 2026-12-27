use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use rust_i18n::t;

use crate::project_state::{database_opening_lock, older_database_opening_lock};

use super::{
    DatabaseError, DbSchemaKind, LockFile,
    driver::{BUSY_DATABASE_PATIENCE, SqliteOnBlockingThreads},
    ensure_schema_version,
    error::is_busy,
    older_versions::forget_older_coordination,
    share_lock_before,
    strings::OPERATION_OPEN,
};

pub(crate) async fn connect(
    path: &Path,
    models: toasty::ModelSet,
) -> Result<toasty::Db, DatabaseError> {
    create_parent(path)?;
    let deadline = Instant::now() + BUSY_DATABASE_PATIENCE;
    connect_before(deadline, path, models, None).await
}

pub(crate) async fn open_database(
    path: &Path,
    models: toasty::ModelSet,
    kind: DbSchemaKind,
) -> Result<toasty::Db, DatabaseError> {
    create_parent(path)?;
    let deadline = Instant::now() + BUSY_DATABASE_PATIENCE;
    let opening_lock = database_opening_lock(path);
    let _opening = LockFile::acquire_before(opening_lock.clone(), deadline)
        .await
        .map_err(not_locked(opening_lock))?;
    let older_opening_lock = older_database_opening_lock(path);
    let older_versions_kept_out = share_lock_before(&older_opening_lock, deadline)
        .await
        .map_err(not_locked(older_opening_lock))?;
    let mut db = connect_before(deadline, path, models, Some(older_versions_kept_out)).await?;
    ensure_schema_version(&mut db, path, &t!(OPERATION_OPEN), kind).await?;
    Ok(db)
}

fn not_locked(path: PathBuf) -> impl FnOnce(io::Error) -> DatabaseError {
    move |source| DatabaseError::Lock { path, source }
}

async fn connect_before(
    deadline: Instant,
    path: &Path,
    models: toasty::ModelSet,
    older_versions_kept_out: Option<File>,
) -> Result<toasty::Db, DatabaseError> {
    forget_older_coordination(path)?;
    let older_versions_kept_out = older_versions_kept_out.map(Arc::new);
    let mut attempt = 0u32;
    loop {
        let driver = SqliteOnBlockingThreads::file(path, older_versions_kept_out.clone());
        match connect_once(driver, models.clone()).await {
            Err(error) if is_busy(&error) && Instant::now() < deadline => {
                attempt += 1;
                tokio::time::sleep(retry_delay(attempt)).await;
            }
            finished => return finished.map_err(failure(path, t!(OPERATION_OPEN))),
        }
    }
}

async fn connect_once(
    driver: SqliteOnBlockingThreads,
    models: toasty::ModelSet,
) -> toasty::Result<toasty::Db> {
    let mut db = toasty::Db::builder().models(models).build(driver).await?;
    toasty::sql::query("SELECT 1").exec(&mut db).await?;
    Ok(db)
}

pub(crate) fn create_parent(path: &Path) -> Result<(), DatabaseError> {
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    std::fs::create_dir_all(parent).map_err(|source| DatabaseError::CreateDirectory {
        path: parent.to_path_buf(),
        source,
    })
}

pub(crate) async fn checkpoint_wal_truncate(db: &mut toasty::Db) {
    let _ = toasty::sql::query("PRAGMA wal_checkpoint(TRUNCATE)")
        .exec(db)
        .await;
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
