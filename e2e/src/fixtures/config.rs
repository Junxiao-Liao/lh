use std::{collections::BTreeSet, fs, num::NonZeroU16};

use lh_core::api::config::WriteScope;

use super::{
    db::{escape_sql, execute_statements, query_strings},
    workspace::TestFixture,
};

pub struct SessionSnapshot {
    pub all: Vec<lh_core::api::session::MessageEntry>,
    pub active: Vec<lh_core::api::session::MessageEntry>,
    pub metadata: lh_core::api::session::SessionMetadata,
}

fn block_on_fixture<F, T>(future: F) -> T
where
    F: std::future::Future<Output = T> + Send,
    T: Send,
{
    if tokio::runtime::Handle::try_current().is_ok() {
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let runtime = tokio::runtime::Runtime::new().unwrap_or_else(|error| {
                        panic!("failed to create fixture runtime: {error}")
                    });
                    runtime.block_on(future)
                })
                .join()
                .unwrap_or_else(|payload| std::panic::resume_unwind(payload))
        })
    } else {
        let runtime = tokio::runtime::Runtime::new()
            .unwrap_or_else(|error| panic!("failed to create fixture runtime: {error}"));
        runtime.block_on(future)
    }
}

impl TestFixture {
    pub async fn ensure_databases_initialized_async(&self) {
        let project_db = self.project_config_db();
        if !project_db.is_file() {
            lh_core::bootstrap::initialize_config_database(&project_db, WriteScope::Project)
                .await
                .unwrap_or_else(|error| {
                    panic!(
                        "failed to initialize project config db {}: {error}",
                        project_db.display()
                    )
                });
        }
        let global_db = self.global_config_db();
        if !global_db.is_file() {
            lh_core::bootstrap::initialize_config_database(&global_db, WriteScope::Global)
                .await
                .unwrap_or_else(|error| {
                    panic!(
                        "failed to initialize global config db {}: {error}",
                        global_db.display()
                    )
                });
        }
    }

    pub fn ensure_databases_initialized(&self) {
        if self.project_config_db().is_file() && self.global_config_db().is_file() {
            return;
        }
        block_on_fixture(self.ensure_databases_initialized_async());
    }

    pub async fn configure_model(&self, model: &str) {
        self.configure_key_async("model", model).await;
    }

    pub async fn configure_model_and_delegates(&self, model: &str) {
        self.configure_key_async("model", model).await;
        self.configure_key_async("subagents.default_model", model)
            .await;
        self.configure_key_async("dynamic_workflows.default_model", model)
            .await;
    }

    pub async fn configure_key_async(&self, key: &str, value: &str) {
        self.configure_scoped_async(key, value, WriteScope::Project)
            .await;
    }

    pub async fn configure_scoped_async(&self, key: &str, value: &str, scope: WriteScope) {
        self.ensure_databases_initialized_async().await;
        let db_path = match scope {
            WriteScope::Project => self.project_config_db(),
            WriteScope::Global => self.global_config_db(),
        };
        let statement = format!(
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('{}', '{}', 1)",
            escape_sql(key),
            escape_sql(value)
        );
        execute_statements(&db_path, &[&statement]).await;
    }

    pub fn configure_key(&self, key: &str, value: &str) {
        block_on_fixture(self.configure_key_async(key, value));
    }

    pub fn configure_scoped_value(&self, key: &str, value: &str, scope: WriteScope) {
        block_on_fixture(self.configure_scoped_async(key, value, scope));
    }

    pub fn configure_model_blocking(&self, model: &str) {
        self.configure_key("model", model);
    }

    pub fn project_config_value(&self, key: &str) -> Option<String> {
        block_on_fixture(async {
            if self.project_config_db().is_file() {
                let rows = query_strings(
                    &self.project_config_db(),
                    &format!(
                        "SELECT value FROM configuration WHERE key = '{}'",
                        escape_sql(key)
                    ),
                )
                .await;
                if let Some(value) = rows.into_iter().next() {
                    return Some(value);
                }
            }
            if self.global_config_db().is_file() {
                return query_strings(
                    &self.global_config_db(),
                    &format!(
                        "SELECT value FROM configuration WHERE key = '{}'",
                        escape_sql(key)
                    ),
                )
                .await
                .into_iter()
                .next();
            }
            None
        })
    }

    pub fn seed_model_protocol(&self, model_ref: &str, protocol: &str) {
        self.ensure_databases_initialized();
        let db_path = self.project_config_db();
        let statement = format!(
            "INSERT OR REPLACE INTO model_protocol (model_ref, protocol, updated_at_ms) VALUES ('{}', '{}', 1)",
            escape_sql(model_ref),
            escape_sql(protocol)
        );
        block_on_fixture(execute_statements(&db_path, &[&statement]));
    }

    pub fn seed_model_protocol_scoped(&self, scope: WriteScope, model_ref: &str, protocol: &str) {
        self.ensure_databases_initialized();
        let db_path = match scope {
            WriteScope::Project => self.project_config_db(),
            WriteScope::Global => self.global_config_db(),
        };
        let statement = format!(
            "INSERT OR REPLACE INTO model_protocol (model_ref, protocol, updated_at_ms) VALUES ('{}', '{}', 1)",
            escape_sql(model_ref),
            escape_sql(protocol)
        );
        block_on_fixture(execute_statements(&db_path, &[&statement]));
    }

    pub fn read_model_protocol(&self, model_ref: &str) -> Option<String> {
        if !self.project_config_db().is_file() {
            return None;
        }
        block_on_fixture(async {
            query_strings(
                &self.project_config_db(),
                &format!(
                    "SELECT protocol FROM model_protocol WHERE model_ref = '{}'",
                    escape_sql(model_ref)
                ),
            )
            .await
            .into_iter()
            .next()
        })
    }

    pub fn session_ids(&self) -> BTreeSet<String> {
        fs::read_dir(self.sessions_dir())
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                (path.extension().and_then(|extension| extension.to_str()) == Some("db"))
                    .then(|| {
                        path.file_stem()
                            .and_then(|stem| stem.to_str())
                            .map(str::to_owned)
                    })
                    .flatten()
            })
            .collect()
    }

    pub fn only_session_id(&self) -> String {
        let ids = self.session_ids();
        assert_eq!(ids.len(), 1, "session ids: {ids:?}");
        ids.into_iter()
            .next()
            .unwrap_or_else(|| panic!("expected one session id"))
    }

    pub fn try_snapshot_session(&self, id: &str) -> Result<SessionSnapshot, String> {
        let sessions_dir = self.sessions_dir();
        let id = id.to_owned();
        block_on_fixture(async move {
            let session_id =
                lh_core::api::storage::SessionId::new(id).map_err(|error| error.to_string())?;
            let view = lh_core::bootstrap::open_read_only_session(&sessions_dir, &session_id)
                .await
                .map_err(|error| error.to_string())?;
            let metadata = view.metadata().await.map_err(|error| error.to_string())?;
            let limit =
                NonZeroU16::new(500).unwrap_or_else(|| panic!("non-zero snapshot page limit"));
            let mut all = Vec::new();
            let mut after = None;
            loop {
                let page = view
                    .history_page(after, limit)
                    .await
                    .map_err(|error| error.to_string())?;
                if page.is_empty() {
                    break;
                }
                after = page.last().map(|entry| entry.ordinal);
                all.extend(page);
            }
            let active = view
                .active_branch_entries()
                .await
                .map_err(|error| error.to_string())?;
            Ok(SessionSnapshot {
                all,
                active,
                metadata,
            })
        })
    }

    pub fn session_grant_count(&self, id: &str) -> usize {
        let sessions_dir = self.sessions_dir();
        let id = id.to_owned();
        block_on_fixture(async move {
            let session_id = lh_core::api::storage::SessionId::new(id)
                .unwrap_or_else(|error| panic!("invalid session id: {error}"));
            let database = lh_core::bootstrap::open_session(
                &sessions_dir,
                &session_id,
                lh_core::api::storage::TimestampMs(1),
            )
            .await
            .unwrap_or_else(|error| panic!("failed to open session: {error}"));
            lh_core::api::tools::SessionGrants::new(&database)
                .grants()
                .await
                .unwrap_or_else(|error| panic!("failed to read session grants: {error}"))
                .len()
        })
    }

    pub fn record_session_grant(&self, id: &str) {
        let sessions_dir = self.sessions_dir();
        let id = id.to_owned();
        block_on_fixture(async move {
            let session_id = lh_core::api::storage::SessionId::new(id)
                .unwrap_or_else(|error| panic!("invalid session id: {error}"));
            let database = lh_core::bootstrap::open_session(
                &sessions_dir,
                &session_id,
                lh_core::api::storage::TimestampMs(1),
            )
            .await
            .unwrap_or_else(|error| panic!("failed to open session: {error}"));
            lh_core::api::tools::SessionGrants::new(&database)
                .record(
                    &lh_core::api::tools::GrantColumns::command("bash", "echo isolated", "."),
                    lh_core::api::storage::TimestampMs(1),
                )
                .await
                .unwrap_or_else(|error| panic!("failed to record session grant: {error}"));
        });
    }
}
