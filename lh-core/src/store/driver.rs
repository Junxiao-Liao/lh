use std::borrow::Cow;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use toasty_core::Result;
use toasty_core::driver::{Capability, ConnectContext, Connection, Driver};
use toasty_driver_sqlite::{JournalMode, Sqlite, Synchronous};

use super::{
    connection_thread::connect_on_own_thread, schema_version::DbSchemaKind,
    session_write_timing::SessionWriteTiming,
};

pub(super) const BUSY_DATABASE_PATIENCE: Duration = Duration::from_secs(60);
const BUSY_LOG_DATABASE_PATIENCE: Duration = Duration::from_millis(500);
const LOG_DATABASE_PAGES: &str = "8192";
const JOURNAL_SIZE_LIMIT_BYTES: &str = "8388608";
const WAL_AUTOCHECKPOINT_PAGES: &str = "1000";

pub(super) fn patience_with_busy(kind: DbSchemaKind) -> Duration {
    match kind {
        DbSchemaKind::Log => BUSY_LOG_DATABASE_PATIENCE,
        _ => BUSY_DATABASE_PATIENCE,
    }
}

#[derive(Debug)]
pub(super) struct SqliteOnOwnThreads {
    sqlite: Arc<Sqlite>,
    timed_session_database: Option<PathBuf>,
    _older_versions_kept_out: Option<Arc<File>>,
}

impl SqliteOnOwnThreads {
    pub(super) fn file(
        path: &Path,
        kind: DbSchemaKind,
        older_versions_kept_out: Option<Arc<File>>,
    ) -> Self {
        let sqlite = Sqlite::open(path)
            .busy_timeout(patience_with_busy(kind))
            .foreign_keys(false)
            .journal_mode(JournalMode::Wal)
            .synchronous(Synchronous::Normal)
            .pragma("journal_size_limit", JOURNAL_SIZE_LIMIT_BYTES)
            .pragma("wal_autocheckpoint", WAL_AUTOCHECKPOINT_PAGES);
        let sqlite = match kind {
            DbSchemaKind::Log => sqlite.pragma("max_page_count", LOG_DATABASE_PAGES),
            _ => sqlite,
        };
        Self {
            sqlite: Arc::new(sqlite),
            timed_session_database: (kind == DbSchemaKind::Session).then(|| path.to_path_buf()),
            _older_versions_kept_out: older_versions_kept_out,
        }
    }
}

#[async_trait::async_trait]
impl Driver for SqliteOnOwnThreads {
    fn url(&self) -> Cow<'_, str> {
        self.sqlite.url()
    }

    fn capability(&self) -> &'static Capability {
        self.sqlite.capability()
    }

    async fn connect(&self, context: &ConnectContext) -> Result<Box<dyn Connection>> {
        let write_timing = self
            .timed_session_database
            .as_deref()
            .map(SessionWriteTiming::of_session_database);
        let connection =
            connect_on_own_thread(Arc::clone(&self.sqlite), context.clone(), write_timing).await?;
        Ok(Box::new(connection))
    }

    fn max_connections(&self) -> Option<usize> {
        self.sqlite.max_connections()
    }

    async fn reset_db(&self) -> Result<()> {
        self.sqlite.reset_db().await
    }
}
