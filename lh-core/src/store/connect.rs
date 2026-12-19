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

#[derive(Debug)]
struct PragmaTurso {
    inner: toasty_driver_turso::Turso,
}

impl PragmaTurso {
    fn file(path: &Path) -> Self {
        Self {
            inner: toasty_driver_turso::Turso::file(path)
                .experimental_multiprocess_wal(!cfg!(windows)),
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

pub(crate) async fn connect_with(
    path: &Path,
    models: toasty::ModelSet,
    operation: impl Into<String>,
) -> Result<toasty::Db, DatabaseError> {
    let operation = operation.into();
    let mut attempt = 0u32;
    loop {
        let result: Result<toasty::Db, toasty::Error> = async {
            let mut db = toasty::Db::builder()
                .models(models.clone())
                .build(PragmaTurso::file(path))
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
            Err(error) => return Err(failure::<DatabaseError>(path, operation)(error)),
        }
    }
}

fn transient_connect_error(error: &toasty::Error) -> bool {
    if error.is_serialization_failure() || error.is_connection_lost() {
        return true;
    }
    let message = error.to_string().to_ascii_lowercase();
    ["lock", "busy", "snapshot"]
        .iter()
        .any(|part| message.contains(part))
}

fn retry_delay(attempt: u32) -> Duration {
    let jitter = u64::from(rand::random::<u8>() % 17);
    Duration::from_millis(u64::from(attempt.min(8)) * 15 + jitter)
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
