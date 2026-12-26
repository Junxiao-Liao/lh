use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::api::storage::{SessionId, TimestampMs};

use super::{config::block_on_fixture, db::execute_statements, workspace::TestFixture};

const MS_PER_HOUR: i64 = 60 * 60 * 1000;

pub fn hours_ago_ms(hours: i64) -> i64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_else(|error| panic!("system clock is before 1970: {error}"))
        .as_millis() as i64;
    now - hours * MS_PER_HOUR
}

pub fn days_ago_ms(days: i64) -> i64 {
    hours_ago_ms(days * 24)
}

impl TestFixture {
    pub fn session_db(&self, id: &str) -> PathBuf {
        self.sessions_dir().join(format!("{id}.db"))
    }

    pub fn create_session_database(&self, id: &str, created_ms: i64) {
        fs::create_dir_all(self.sessions_dir())
            .unwrap_or_else(|error| panic!("failed to create the sessions directory: {error}"));
        let session_id =
            SessionId::new(id).unwrap_or_else(|error| panic!("invalid session id {id}: {error}"));
        block_on_fixture(async {
            lh_core::bootstrap::open_session(
                &self.sessions_dir(),
                &session_id,
                TimestampMs(created_ms),
            )
            .await
            .map_or_else(
                |error| panic!("failed to create session {id}: {error}"),
                drop,
            );
        });
    }

    pub async fn seed_session(&self, id: &str, last_used_ms: i64) {
        self.create_session_database(id, last_used_ms);
        self.set_session_last_used(id, last_used_ms).await;
    }

    pub async fn seed_child_session(&self, id: &str, parent_id: &str, last_used_ms: i64) {
        self.seed_session(id, last_used_ms).await;
        execute_statements(
            &self.session_db(id),
            &[&format!(
                "UPDATE session_metadata SET parent_session_id = '{parent_id}'"
            )],
        )
        .await;
    }

    pub async fn set_session_last_used(&self, id: &str, last_used_ms: i64) {
        execute_statements(
            &self.session_db(id),
            &[
                &format!("UPDATE session_metadata SET updated_at_ms = {last_used_ms}"),
                &format!("UPDATE transcript_branch SET updated_at_ms = {last_used_ms}"),
            ],
        )
        .await;
    }
}
