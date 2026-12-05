use std::path::Path;

use rust_i18n::t;

use super::{DatabaseError, strings::OPERATION_OPEN};

pub(crate) async fn connect(
    path: &Path,
    models: toasty::ModelSet,
) -> Result<toasty::Db, DatabaseError> {
    connect_with(path, models, t!(OPERATION_OPEN)).await
}

pub(crate) async fn connect_with(
    path: &Path,
    models: toasty::ModelSet,
    operation: impl Into<String>,
) -> Result<toasty::Db, DatabaseError> {
    let operation = operation.into();
    let mut db = toasty::Db::builder()
        .models(models)
        .build(toasty_driver_turso::Turso::file(path))
        .await
        .map_err(failure::<DatabaseError>(path, operation))?;
    apply_connection_pragmas(&mut db).await;
    Ok(db)
}

async fn apply_connection_pragmas(db: &mut toasty::Db) {
    let _ = toasty::sql::query("PRAGMA busy_timeout = 5000")
        .exec(db)
        .await;
    let _ = toasty::sql::query("PRAGMA journal_mode = WAL")
        .exec(db)
        .await;
    let _ = toasty::sql::query("PRAGMA synchronous = NORMAL")
        .exec(db)
        .await;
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
