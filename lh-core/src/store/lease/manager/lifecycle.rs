use std::sync::{Arc, Weak, atomic::Ordering};
use std::time::{Duration, Instant};

use tokio::sync::Notify;

use crate::{
    project_state::database_access_lock,
    store::{
        DatabaseError, LockFile,
        connect::{SchemaInitialization, create_parent, open_database},
        lease::policy::LeaseMode,
    },
};

use super::{
    DbFileIdentity, DriverDropSignal, Generation, ManagerInner, ManagerState, OpenFailure,
    lock_state,
};

const RETRY_OPEN_AFTER: Duration = Duration::from_millis(50);

pub(super) async fn open_task(inner: Arc<ManagerInner>) {
    let attempt = inner.next_generation.fetch_add(1, Ordering::AcqRel);
    let result = open_generation(Arc::clone(&inner), attempt).await;
    {
        let mut state = lock_state(&inner);
        *state = match result {
            Ok(generation) => ManagerState::Open { generation },
            Err(error) => ManagerState::Closed {
                cooldown_until: Some(Instant::now() + RETRY_OPEN_AFTER),
                want_open: false,
                failure: Some(OpenFailure {
                    attempt,
                    error: Arc::new(error),
                }),
            },
        };
    }
    inner.state_changed.notify_waiters();
}

async fn close_task(inner: Arc<ManagerInner>, generation: Generation, max_lifetime: bool) {
    close_generation(Arc::clone(&inner), generation, max_lifetime).await;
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
                failure: None,
            };
        }
    }
    inner.state_changed.notify_waiters();
    inner.supervisor_wake.notify_one();
}

struct SupervisorStep {
    wait: Duration,
    spawn_open: bool,
    close_now: Option<(Generation, bool)>,
    mark_draining: bool,
}

fn evaluate_supervisor_state(inner: &ManagerInner) -> SupervisorStep {
    let mut step = SupervisorStep {
        wait: Duration::from_millis(50),
        spawn_open: false,
        close_now: None,
        mark_draining: false,
    };
    let mut state = lock_state(inner);
    match &mut *state {
        ManagerState::Closed {
            cooldown_until,
            want_open: true,
            ..
        } => {
            let cooldown =
                cooldown_until.map(|until| until.saturating_duration_since(Instant::now()));
            match cooldown.filter(|left| !left.is_zero()) {
                Some(left) => step.wait = left,
                None => {
                    *state = ManagerState::Opening;
                    step.spawn_open = true;
                }
            }
        }
        ManagerState::Closed {
            want_open: false, ..
        } => {
            step.wait = Duration::from_millis(200);
        }
        ManagerState::Opening | ManagerState::Closing => {
            step.wait = Duration::from_millis(20);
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
                    step.close_now = Some((generation, false));
                }
            } else if max_hit {
                step.mark_draining = true;
            } else {
                let idle_in = inner
                    .policy
                    .idle_close
                    .map(|idle| idle.saturating_sub(now.duration_since(generation.last_activity)));
                let max_in = inner
                    .policy
                    .max_generation_lifetime
                    .map(|max| max.saturating_sub(now.duration_since(generation.opened_at)));
                step.wait = [idle_in, max_in]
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
                    step.close_now = Some((generation, max_lifetime));
                }
            } else {
                step.wait = Duration::from_millis(10);
            }
        }
    }
    step
}

pub(super) async fn supervisor_loop(weak: Weak<ManagerInner>, wake: Arc<Notify>) {
    loop {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let step = evaluate_supervisor_state(&inner);
        if step.mark_draining {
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
        if step.spawn_open {
            let task_inner = Arc::clone(&inner);
            tokio::spawn(async move {
                open_task(task_inner).await;
            });
        }
        if let Some((generation, max_lifetime)) = step.close_now {
            let task_inner = Arc::clone(&inner);
            tokio::spawn(async move {
                close_task(task_inner, generation, max_lifetime).await;
            });
        }
        drop(inner);
        tokio::select! {
            _ = wake.notified() => {}
            _ = tokio::time::sleep(step.wait) => {}
        }
    }
}

async fn open_generation(inner: Arc<ManagerInner>, id: u64) -> Result<Generation, DatabaseError> {
    create_parent(&inner.path)?;
    let deadline = Instant::now() + inner.policy.acquire_timeout;
    let lock = if inner.policy.mode == LeaseMode::ExclusiveLease {
        let lock_path = database_access_lock(&inner.path);
        let lock = LockFile::acquire_before(lock_path.clone(), deadline)
            .await
            .map_err(|source| DatabaseError::Lock {
                path: lock_path,
                source,
            })?;
        Some(lock)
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
        initialize_schema.then_some(SchemaInitialization {
            kind: inner.schema_kind,
            lock_deadline: deadline,
        }),
    )
    .await?;
    {
        let mut ready = inner
            .schema_ready
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *ready = DbFileIdentity::read(&inner.path);
    }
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
