use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use tokio::sync::Mutex;

const FIRST_PAUSE: Duration = Duration::from_millis(500);
const LONGEST_PAUSE: Duration = Duration::from_secs(8);

struct FailedConnection {
    config_hash: String,
    failures_in_a_row: u32,
    reason: String,
    retry_at: Instant,
}

pub(super) struct RetryPause {
    pub(super) remaining: Duration,
    pub(super) reason: String,
}

#[derive(Default)]
pub(super) struct FailedConnections {
    by_server: Mutex<HashMap<String, FailedConnection>>,
}

impl FailedConnections {
    pub(super) async fn record(&self, server_name: &str, config_hash: String, reason: String) {
        let mut by_server = self.by_server.lock().await;
        let earlier_failures = by_server
            .get(server_name)
            .filter(|failed| failed.config_hash == config_hash)
            .map_or(0, |failed| failed.failures_in_a_row);
        by_server.insert(
            server_name.to_owned(),
            FailedConnection {
                config_hash,
                failures_in_a_row: earlier_failures.saturating_add(1),
                reason,
                retry_at: Instant::now() + pause_after(earlier_failures),
            },
        );
    }

    pub(super) async fn forget(&self, server_name: &str) {
        self.by_server.lock().await.remove(server_name);
    }

    pub(super) async fn forget_all(&self) {
        self.by_server.lock().await.clear();
    }

    pub(super) async fn pause(&self, server_name: &str, config_hash: &str) -> Option<RetryPause> {
        let by_server = self.by_server.lock().await;
        let failed = by_server
            .get(server_name)
            .filter(|failed| failed.config_hash == config_hash)?;
        let remaining = failed.retry_at.saturating_duration_since(Instant::now());
        (!remaining.is_zero()).then(|| RetryPause {
            remaining,
            reason: failed.reason.clone(),
        })
    }
}

fn pause_after(earlier_failures: u32) -> Duration {
    FIRST_PAUSE
        .saturating_mul(2u32.saturating_pow(earlier_failures))
        .min(LONGEST_PAUSE)
}
