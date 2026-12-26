use std::time::Duration;

pub(crate) const BUSY_DATABASE_PATIENCE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DbKind {
    Config,
    Project,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LeaseMode {
    ExclusiveLease,
    MultiprocessWal,
}

#[derive(Clone, Debug)]
pub(crate) struct LeasePolicy {
    pub(crate) mode: LeaseMode,
    pub(crate) idle_close: Option<Duration>,
    pub(crate) max_generation_lifetime: Option<Duration>,
    pub(crate) post_drain_cooldown: Option<Duration>,
    pub(crate) acquire_timeout: Duration,
}

impl LeasePolicy {
    pub(crate) fn for_current_platform(kind: DbKind) -> Self {
        let override_mode = std::env::var("LH_DB_LEASE_POLICY")
            .ok()
            .and_then(|value| match value.as_str() {
                "exclusive" => Some(LeaseMode::ExclusiveLease),
                "wal" => Some(LeaseMode::MultiprocessWal),
                _ => None,
            });
        let mode = override_mode.unwrap_or(if cfg!(windows) {
            LeaseMode::ExclusiveLease
        } else {
            LeaseMode::MultiprocessWal
        });
        Self::for_mode(kind, mode)
    }

    pub(crate) fn for_mode(kind: DbKind, mode: LeaseMode) -> Self {
        match mode {
            LeaseMode::MultiprocessWal => Self {
                mode,
                idle_close: None,
                max_generation_lifetime: None,
                post_drain_cooldown: None,
                acquire_timeout: BUSY_DATABASE_PATIENCE,
            },
            LeaseMode::ExclusiveLease => {
                let (idle_close, max_generation_lifetime) = match kind {
                    DbKind::Config => (Duration::from_millis(30), Duration::from_millis(250)),
                    DbKind::Project => (Duration::from_millis(100), Duration::from_millis(500)),
                };
                Self {
                    mode,
                    idle_close: Some(idle_close),
                    max_generation_lifetime: Some(max_generation_lifetime),
                    post_drain_cooldown: Some(Duration::from_millis(20)),
                    acquire_timeout: BUSY_DATABASE_PATIENCE,
                }
            }
        }
    }
}
