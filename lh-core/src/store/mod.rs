mod error;
mod lazy_database;
mod session_database;
mod strings;
mod types;
mod validation;

pub use error::DatabaseError;
pub(crate) use lazy_database::LazyDatabase;
pub use session_database::SessionDatabase;
pub use types::{
    EntryKind, EntryOrdinal, EntryTreeError, ModelMessage, ModelReference, ModelRequest,
    ModelResponse, ProviderError, RequestConstructionError, SessionId, Termination, TimestampMs,
    ToolCall,
};
pub(crate) use validation::{ensure_payload, valid_id};

use std::path::Path;

pub(crate) async fn connect(
    path: &Path,
    models: toasty::ModelSet,
) -> Result<toasty::Db, DatabaseError> {
    connect_with(path, models, rust_i18n::t!(strings::OPERATION_OPEN)).await
}

pub(crate) async fn connect_with(
    path: &Path,
    models: toasty::ModelSet,
    operation: impl Into<String>,
) -> Result<toasty::Db, DatabaseError> {
    toasty::Db::builder()
        .models(models)
        .build(toasty_driver_turso::Turso::file(path))
        .await
        .map_err(failure::<DatabaseError>(path, operation))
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
