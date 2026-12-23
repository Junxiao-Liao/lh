mod lifecycle;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, Weak};
use std::time::{Duration, Instant, SystemTime};

use tokio::sync::Notify;

use crate::store::{
    DbSchemaKind, DatabaseError,
    lease::{file_lock::acquire_access_lock, policy::{DbKind, LeaseMode, LeasePolicy}},
};

use self::lifecycle::{open_task, supervisor_loop};

#[derive(Clone)]
pub(crate) struct LeaseManager {
    inner: Arc<ManagerInner>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DbFileIdentity {
    pub(super) len: u64,
    created: Option<SystemTime>,
    modified: Option<SystemTime>,
}

impl DbFileIdentity {
    pub(super) fn read(path: &Path) -> Option<Self> {
        let metadata = std::fs::metadata(path).ok()?;
        Some(Self {
            len: metadata.len(),
            created: metadata.created().ok(),
            modified: metadata.modified().ok(),
        })
    }
}

pub(crate) struct ManagerInner {
    pub(crate) path: PathBuf,
    pub(crate) policy: LeasePolicy,
    pub(crate) models: toasty::ModelSet,
    pub(crate) schema_kind: DbSchemaKind,
    pub(super) state: StdMutex<ManagerState>,
    pub(super) state_changed: Notify,
    pub(super) supervisor_wake: Arc<Notify>,
    pub(super) supervisor_running: AtomicBool,
    pub(super) next_generation: AtomicU64,
    pub(super) schema_ready: StdMutex<Option<DbFileIdentity>>,
    pub(super) unsupported_schema_version: StdMutex<Option<(i64, i64)>>,
}

impl Drop for ManagerInner {
    fn drop(&mut self) {
        self.supervisor_wake.notify_one();
    }
}

pub(super) struct Generation {
    pub(super) id: u64,
    pub(super) db: toasty::Db,
    pub(super) active_leases: usize,
    pub(super) opened_at: Instant,
    pub(super) last_activity: Instant,
    pub(super) drop_signal: std::sync::Weak<DriverDropSignal>,
}

pub(super) enum ManagerState {
    Closed {
        cooldown_until: Option<Instant>,
        want_open: bool,
    },
    Opening,
    Open {
        generation: Generation,
    },
    Draining {
        generation: Generation,
        max_lifetime: bool,
    },
    Closing,
}

#[derive(Debug)]
pub(crate) struct DriverDropSignal {
    _private: (),
}

impl DriverDropSignal {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self { _private: () })
    }
}

pub(crate) struct DatabaseLease {
    db: Option<toasty::Db>,
    manager: Arc<ManagerInner>,
    generation_id: u64,
}

impl DatabaseLease {
    pub(crate) fn db(&self) -> &toasty::Db {
        match self.db.as_ref() {
            Some(db) => db,
            None => unreachable!("lease database only absent during drop"),
        }
    }

    pub(crate) fn db_mut(&mut self) -> &mut toasty::Db {
        match self.db.as_mut() {
            Some(db) => db,
            None => unreachable!("lease database only absent during drop"),
        }
    }
}

impl std::ops::Deref for DatabaseLease {
    type Target = toasty::Db;

    fn deref(&self) -> &Self::Target {
        self.db()
    }
}

impl std::ops::DerefMut for DatabaseLease {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.db_mut()
    }
}

impl Drop for DatabaseLease {
    fn drop(&mut self) {
        drop(self.db.take());
        {
            let mut state = lock_state(&self.manager);
            let generation = match &mut *state {
                ManagerState::Open { generation } | ManagerState::Draining { generation, .. }
                    if generation.id == self.generation_id =>
                {
                    Some(generation)
                }
                _ => None,
            };
            if let Some(generation) = generation {
                generation.active_leases = generation.active_leases.saturating_sub(1);
                generation.last_activity = Instant::now();
            }
        }
        self.manager.supervisor_wake.notify_one();
    }
}

pub(super) fn lock_state(inner: &ManagerInner) -> std::sync::MutexGuard<'_, ManagerState> {
    inner
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(super) fn registry() -> &'static StdMutex<std::collections::HashMap<PathBuf, std::sync::Weak<ManagerInner>>>
{
    static REGISTRY: std::sync::OnceLock<
        StdMutex<std::collections::HashMap<PathBuf, std::sync::Weak<ManagerInner>>>,
    > = std::sync::OnceLock::new();
    REGISTRY.get_or_init(|| StdMutex::new(std::collections::HashMap::new()))
}

impl LeaseManager {
    pub(crate) fn new(
        path: PathBuf,
        kind: DbKind,
        schema_kind: DbSchemaKind,
        models: toasty::ModelSet,
    ) -> Self {
        let key = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        let registry = registry();
        let mut registry = registry
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(inner) = registry.get(&key).and_then(std::sync::Weak::upgrade) {
            return Self { inner };
        }
        let inner = Arc::new(ManagerInner {
            path,
            policy: LeasePolicy::for_current_platform(kind),
            models,
            schema_kind,
            state: StdMutex::new(ManagerState::Closed {
                cooldown_until: None,
                want_open: false,
            }),
            state_changed: Notify::new(),
            supervisor_wake: Arc::new(Notify::new()),
            supervisor_running: AtomicBool::new(false),
            next_generation: AtomicU64::new(1),
            schema_ready: StdMutex::new(None),
            unsupported_schema_version: StdMutex::new(None),
        });
        registry.insert(key, Arc::downgrade(&inner));
        Self { inner }
    }

    pub(crate) fn path(&self) -> &std::path::Path {
        &self.inner.path
    }

    pub(crate) async fn checkpoint_if_open(&self) {
        let db = {
            let state = lock_state(&self.inner);
            match &*state {
                ManagerState::Open { generation } => Some(generation.db.clone()),
                _ => None,
            }
        };
        if let Some(mut db) = db {
            crate::store::connect::checkpoint_wal_truncate(&mut db).await;
        }
    }

    pub(crate) async fn acquire(
        &self,
        op_name: &'static str,
    ) -> Result<DatabaseLease, DatabaseError> {
        let deadline = Instant::now() + self.inner.policy.acquire_timeout;
        loop {
            let unsupported_version = {
                let unsupported = self
                    .inner
                    .unsupported_schema_version
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                *unsupported
            };
            if let Some((found, supported)) = unsupported_version {
                return Err(DatabaseError::UnsupportedSchemaVersion {
                    path: self.inner.path.clone(),
                    found,
                    supported,
                });
            }
            {
                let mut state = lock_state(&self.inner);
                match &mut *state {
                    ManagerState::Open { generation } => {
                        generation.active_leases += 1;
                        generation.last_activity = Instant::now();
                        return Ok(DatabaseLease {
                            db: Some(generation.db.clone()),
                            manager: Arc::clone(&self.inner),
                            generation_id: generation.id,
                        });
                    }
                    ManagerState::Closed {
                        cooldown_until,
                        want_open,
                    } if cooldown_until.is_none_or(|until| until <= Instant::now()) => {
                        *want_open = true;
                        self.inner.supervisor_wake.notify_one();
                    }
                    _ => {}
                }
            }
            self.ensure_supervisor();
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(DatabaseError::lease_timeout(&self.inner.path, op_name));
            }
            let notified = self.inner.state_changed.notified();
            if tokio::time::timeout(remaining.min(Duration::from_millis(50)), notified)
                .await
                .is_err()
                && Instant::now() >= deadline
            {
                return Err(DatabaseError::lease_timeout(&self.inner.path, op_name));
            }
        }
    }

    fn ensure_supervisor(&self) {
        if self
            .inner
            .supervisor_running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let weak = Arc::downgrade(&self.inner);
            let wake = Arc::clone(&self.inner.supervisor_wake);
            tokio::spawn(async move {
                supervisor_loop(weak, wake).await;
            });
        }
    }
}

