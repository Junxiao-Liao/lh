use std::path::Path;

use rusqlite::{Connection, OpenFlags};
use tokio::task::spawn_blocking;

use super::{driver::BUSY_DATABASE_PATIENCE, older_versions::forget_older_coordination};

pub(crate) async fn with_existing_database<Output: Send + 'static>(
    path: &Path,
    action: impl FnOnce(&Connection) -> rusqlite::Result<Output> + Send + 'static,
) -> Option<Output> {
    let path = path.to_path_buf();
    spawn_blocking(move || {
        forget_older_coordination(&path).ok()?;
        let connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .ok()?;
        connection.busy_timeout(BUSY_DATABASE_PATIENCE).ok()?;
        action(&connection).ok()
    })
    .await
    .ok()
    .flatten()
}
