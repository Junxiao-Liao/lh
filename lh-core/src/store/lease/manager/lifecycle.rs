use std::sync::{Arc, Weak, atomic::Ordering};
use std::time::{Duration, Instant};

use tokio::sync::Notify;

use crate::store::{
    DatabaseError,
    connect::open_database,
    lease::{
        file_lock::{access_lock_path, acquire_access_lock},
        policy::LeaseMode,
    },
};

use super::{
    DbFileIdentity, DriverDropSignal, Generation, ManagerInner, ManagerState, lock_state,
};

pub(super) async fn open_task(inner: Arc<ManagerInner>) {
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
    let mut db = generation.db;
    crate::store::connect::checkpoint_wal_truncate(&mut db).await;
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

pub(super) async fn supervisor_loop(weak: Weak<ManagerInner>, wake: Arc<Notify>) {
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
                    path: access_lock_path(&inner.path),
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
