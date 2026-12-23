use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, Weak};
use std::time::{Duration, Instant, SystemTime};

use tokio::sync::Notify;

use super::file_lock::acquire_access_lock;
use super::policy::{DbKind, LeaseMode, LeasePolicy};
use crate::store::connect::open_database;
use crate::store::{DatabaseError, DbSchemaKind};

#[derive(Clone)]
pub(crate) struct LeaseManager {
    inner: Arc<ManagerInner>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DbFileIdentity {
    len: u64,
    created: Option<SystemTime>,
    modified: Option<SystemTime>,
}

impl DbFileIdentity {
    fn read(path: &Path) -> Option<Self> {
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
    state: StdMutex<ManagerState>,
    state_changed: Notify,
    supervisor_wake: Arc<Notify>,
    supervisor_running: AtomicBool,
    next_generation: AtomicU64,
    schema_ready: StdMutex<Option<DbFileIdentity>>,
    unsupported_schema_version: StdMutex<Option<(i64, i64)>>,
}

impl Drop for ManagerInner {
    fn drop(&mut self) {
        self.supervisor_wake.notify_one();
    }
}

struct Generation {
    id: u64,
    db: toasty::Db,
    active_leases: usize,
    opened_at: Instant,
    last_activity: Instant,
    drop_signal: std::sync::Weak<DriverDropSignal>,
}

enum ManagerState {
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

fn lock_state(inner: &ManagerInner) -> std::sync::MutexGuard<'_, ManagerState> {
    inner
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn registry() -> &'static StdMutex<std::collections::HashMap<PathBuf, std::sync::Weak<ManagerInner>>>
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

async fn open_task(inner: Arc<ManagerInner>) {
    let result = open_generation(inner.clone()).await;
    {
        let mut state = lock_state(&inner);
        match result {
            Ok(generation) => {
                *state = ManagerState::Open { generation };
            }
            Err(error) => {
                if let DatabaseError::UnsupportedSchemaVersion {
                    found, supported, ..
                } = &error
                {
                    let mut unsupported = inner
                        .unsupported_schema_version
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    *unsupported = Some((*found, *supported));
                }
                *state = ManagerState::Closed {
                    cooldown_until: Some(Instant::now() + Duration::from_millis(50)),
                    want_open: false,
                };
            }
        }
    }
    inner.state_changed.notify_waiters();
}

async fn close_task(inner: Arc<ManagerInner>, generation: Generation, max_lifetime: bool) {
    close_generation(inner.clone(), generation, max_lifetime).await;
}

async fn close_generation(inner: Arc<ManagerInner>, generation: Generation, max_lifetime: bool) {
    let db = generation.db;
    let signal = generation.drop_signal;
    tokio::task::spawn_blocking(move || drop(db)).await.ok();
    let started = Instant::now();
    while signal.strong_count() > 0 {
        let pause = if started.elapsed() >= Duration::from_secs(5) {
            Duration::from_millis(10)
        } else {
            Duration::from_millis(3)
        };
        tokio::time::sleep(pause).await;
    }
    {
        let mut state = lock_state(&inner);
        if matches!(&*state, ManagerState::Closing) {
            *state = ManagerState::Closed {
                cooldown_until: if max_lifetime {
                    inner
                        .policy
                        .post_drain_cooldown
                        .map(|gap| Instant::now() + gap)
                } else {
                    None
                },
                want_open: false,
            };
        }
    }
    inner.state_changed.notify_waiters();
    inner.supervisor_wake.notify_one();
}

async fn supervisor_loop(weak: Weak<ManagerInner>, wake: Arc<Notify>) {
    loop {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let mut wait = Duration::from_millis(50);
        let mut spawn_open = false;
        let mut close_now: Option<(Generation, bool)> = None;
        let mut mark_draining = false;
        {
            let mut state = lock_state(&inner);
            match &mut *state {
                ManagerState::Closed {
                    cooldown_until,
                    want_open,
                } => {
                    if *want_open && cooldown_until.is_none_or(|until| until <= Instant::now()) {
                        *state = ManagerState::Opening;
                        spawn_open = true;
                    } else {
                        wait = Duration::from_millis(200);
                    }
                }
                ManagerState::Opening | ManagerState::Closing => {
                    wait = Duration::from_millis(20);
                }
                ManagerState::Open { generation } => {
                    let now = Instant::now();
                    let idle_hit = inner.policy.idle_close.is_some_and(|idle| {
                        generation.active_leases == 0
                            && now.duration_since(generation.last_activity) >= idle
                    });
                    let max_hit = inner
                        .policy
                        .max_generation_lifetime
                        .is_some_and(|max| now.duration_since(generation.opened_at) >= max);
                    if idle_hit {
                        let old = std::mem::replace(&mut *state, ManagerState::Closing);
                        if let ManagerState::Open { generation } = old {
                            close_now = Some((generation, false));
                        }
                    } else if max_hit {
                        mark_draining = true;
                    } else {
                        let idle_in = inner.policy.idle_close.map(|idle| {
                            idle.saturating_sub(now.duration_since(generation.last_activity))
                        });
                        let max_in = inner.policy.max_generation_lifetime.map(|max| {
                            max.saturating_sub(now.duration_since(generation.opened_at))
                        });
                        wait = [idle_in, max_in]
                            .into_iter()
                            .flatten()
                            .min()
                            .unwrap_or(Duration::from_secs(60))
                            .max(Duration::from_millis(5));
                    }
                }
                ManagerState::Draining {
                    generation,
                    max_lifetime,
                } => {
                    if generation.active_leases == 0 {
                        let max_lifetime = *max_lifetime;
                        let old = std::mem::replace(&mut *state, ManagerState::Closing);
                        if let ManagerState::Draining { generation, .. } = old {
                            close_now = Some((generation, max_lifetime));
                        }
                    } else {
                        wait = Duration::from_millis(10);
                    }
                }
            }
        }
        if mark_draining {
            let mut state = lock_state(&inner);
            let old = std::mem::replace(&mut *state, ManagerState::Closing);
            if let ManagerState::Open { generation } = old {
                *state = ManagerState::Draining {
                    generation,
                    max_lifetime: true,
                };
            } else {
                *state = old;
            }
        }
        if spawn_open {
            let task_inner = Arc::clone(&inner);
            tokio::spawn(async move {
                open_task(task_inner).await;
            });
        }
        if let Some((generation, max_lifetime)) = close_now {
            let task_inner = Arc::clone(&inner);
            tokio::spawn(async move {
                close_task(task_inner, generation, max_lifetime).await;
            });
        }
        drop(inner);
        tokio::select! {
            _ = wake.notified() => {}
            _ = tokio::time::sleep(wait) => {}
        }
    }
}

async fn open_generation(inner: Arc<ManagerInner>) -> Result<Generation, DatabaseError> {
    let policy = inner.policy.clone();
    let deadline = Instant::now() + policy.acquire_timeout;
    let lock = if policy.mode == LeaseMode::ExclusiveLease {
        Some(
            acquire_access_lock(&inner.path, &policy, deadline)
                .await
                .map_err(|source| DatabaseError::Lock {
                    path: super::file_lock::access_lock_path(&inner.path),
                    source,
                })?,
        )
    } else {
        None
    };
    let signal = DriverDropSignal::new();
    let weak = Arc::downgrade(&signal);
    let current_identity = DbFileIdentity::read(&inner.path);
    let initialize_schema = {
        let ready = inner
            .schema_ready
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match (*ready, current_identity) {
            (Some(recorded), Some(current)) => recorded != current,
            _ => true,
        }
    };
    let db = open_database(
        &inner.path,
        inner.models.clone(),
        lock,
        signal,
        initialize_schema,
        inner.schema_kind,
    )
    .await?;
    {
        let mut ready = inner
            .schema_ready
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *ready = DbFileIdentity::read(&inner.path);
    }
    let id = inner.next_generation.fetch_add(1, Ordering::AcqRel);
    let now = Instant::now();
    Ok(Generation {
        id,
        db,
        active_leases: 0,
        opened_at: now,
        last_activity: now,
        drop_signal: weak,
    })
}
