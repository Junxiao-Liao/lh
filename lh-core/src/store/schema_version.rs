use std::path::Path;

use super::{DatabaseError, connect::failure};

pub(crate) const SCHEMA_VERSION: i64 = 1;

pub(crate) async fn read_user_version(
    db: &mut toasty::Db,
    path: &Path,
    operation: &str,
) -> Result<i64, DatabaseError> {
    let rows = toasty::sql::query("PRAGMA user_version")
        .exec(db)
        .await
        .map_err(failure::<DatabaseError>(path, operation))?;
    let version = rows
        .first()
        .and_then(|row| row.as_record())
        .and_then(|record| record.fields.first())
        .and_then(value_as_i64)
        .unwrap_or(0);
    Ok(version)
}

pub(crate) async fn set_user_version(
    db: &mut toasty::Db,
    path: &Path,
    operation: &str,
    version: i64,
) -> Result<(), DatabaseError> {
    let statement = format!("PRAGMA user_version = {version}");
    toasty::sql::query(&statement)
        .exec(db)
        .await
        .map_err(failure::<DatabaseError>(path, operation))?;
    Ok(())
}

pub(crate) async fn ensure_schema_version(
    db: &mut toasty::Db,
    path: &Path,
    operation: &str,
) -> Result<bool, DatabaseError> {
    let version = read_user_version(db, path, operation).await?;
    if version > SCHEMA_VERSION {
        return Err(DatabaseError::UnsupportedSchemaVersion {
            path: path.to_path_buf(),
            found: version,
            supported: SCHEMA_VERSION,
        });
    }
    if version == SCHEMA_VERSION {
        return Ok(false);
    }
    if version == 0 {
        db.push_schema()
            .await
            .map_err(failure::<DatabaseError>(path, operation))?;
        set_user_version(db, path, operation, SCHEMA_VERSION).await?;
        return Ok(true);
    }
    apply_migrations(db, path, operation, version).await?;
    set_user_version(db, path, operation, SCHEMA_VERSION).await?;
    Ok(false)
}

async fn apply_migrations(
    _db: &mut toasty::Db,
    _path: &Path,
    _operation: &str,
    _from_version: i64,
) -> Result<(), DatabaseError> {
    Ok(())
}

fn value_as_i64(value: &toasty::stmt::Value) -> Option<i64> {
    match value {
        toasty::stmt::Value::I8(v) => Some(i64::from(*v)),
        toasty::stmt::Value::I16(v) => Some(i64::from(*v)),
        toasty::stmt::Value::I32(v) => Some(i64::from(*v)),
        toasty::stmt::Value::I64(v) => Some(*v),
        toasty::stmt::Value::U8(v) => Some(i64::from(*v)),
        toasty::stmt::Value::U16(v) => Some(i64::from(*v)),
        toasty::stmt::Value::U32(v) => Some(i64::from(*v)),
        toasty::stmt::Value::U64(v) => i64::try_from(*v).ok(),
        _ => None,
    }
}
