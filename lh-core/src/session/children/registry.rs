//! The per-session child registry: process-wide concurrency slots in
//! admission order, the live child handles, foreground detach without a
//! restart, and interrupt propagation. A background child runs on its own
//! task and admits its completion to the parent; a foreground child resolves
//! the spawn call with its report.

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use tokio::sync::oneshot;

use crate::{
    agents::{
        BUILTIN_BACKEND, BackendName, ChildRunRecord, ChildRuns, ChildSpawnError,
        ChildSpawnOutcome, ChildSpawnRequest, ChildSpawner, DelegationBackend,
        keys::SubagentsMaxConcurrentKey, resolve_named_backend,
    },
    input_admission::InputAdmission,
    session_debug_log::{DebugEventKind, SessionDebugLog},
    session_events::{ChildDisposition, ChildSummary, SessionEvent, TaskState},
    store::{SessionDatabase, SessionId, TimestampMs},
    tools::tasks::current_timestamp,
};

use super::{
    child_runner::{self, ChildAssembly},
    completion, external_runner,
};

const DETACH_POLL: Duration = Duration::from_millis(25);

/// The process-wide child-turn slots: at most `subagents.max_concurrent`
/// children run at once across sessions; excess spawns queue in admission
/// order and a released slot passes to the longest-waiting spawn.
pub struct ChildSlots {
    state: Mutex<Slots>,
}

#[derive(Default)]
struct Slots {
    active: usize,
    waiters: VecDeque<oneshot::Sender<()>>,
}

impl ChildSlots {
    pub fn process() -> Arc<Self> {
        static PROCESS: LazyLock<Arc<ChildSlots>> =
            LazyLock::new(|| Arc::new(ChildSlots::new()));
        Arc::clone(&PROCESS)
    }

    pub fn new() -> Self {
        Self {
            state: Mutex::new(Slots::default()),
        }
    }

    async fn acquire(&self, cap: usize) {
        loop {
            let receiver = {
                let mut slots = self.lock();
                if slots.active < cap {
                    slots.active += 1;
                    return;
                }
                let (sender, receiver) = oneshot::channel();
                slots.waiters.push_back(sender);
                receiver
            };
            if receiver.await.is_ok() {
                return;
            }
        }
    }

    pub(super) fn release(&self) {
        let mut slots = self.lock();
        while let Some(sender) = slots.waiters.pop_front() {
            if sender.send(()).is_ok() {
                return;
            }
        }
        slots.active = slots.active.saturating_sub(1);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Slots> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Default for ChildSlots {
    fn default() -> Self {
        Self::new()
    }
}

pub(super) struct LiveChild {
    pub summary: ChildSummary,
    pub interrupt: Arc<AtomicBool>,
    pub detach: Arc<AtomicBool>,
    pub terminating: bool,
    pub completion: tokio::sync::watch::Sender<Option<crate::agents::ChildRunResult>>,
}

pub(super) struct Inner {
    pub runs: ChildRuns,
    pub admission: InputAdmission,
    pub events: Arc<dyn crate::session_events::EventSink>,
    pub assembly: ChildAssembly,
    pub slots: Arc<ChildSlots>,
    pub debug_log: Arc<SessionDebugLog>,
    live: Mutex<HashMap<SessionId, LiveChild>>,
}

impl Inner {
    pub(super) fn take_live(&self, child_id: &SessionId) -> Option<LiveChild> {
        self.live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(child_id)
    }
}

pub struct ChildRegistry {
    inner: Arc<Inner>,
}

impl ChildRegistry {
    pub fn new(
        parent_database: &SessionDatabase,
        assembly: ChildAssembly,
        slots: Arc<ChildSlots>,
    ) -> Self {
        let events = Arc::clone(&assembly.events);
        Self {
            inner: Arc::new(Inner {
                runs: ChildRuns::new(parent_database),
                admission: InputAdmission::new(parent_database),
                events,
                assembly,
                slots,
                debug_log: SessionDebugLog::noop(),
                live: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn with_debug_log(
        parent_database: &SessionDatabase,
        assembly: ChildAssembly,
        slots: Arc<ChildSlots>,
        debug_log: Arc<SessionDebugLog>,
    ) -> Self {
        let events = Arc::clone(&assembly.events);
        Self {
            inner: Arc::new(Inner {
                runs: ChildRuns::new(parent_database),
                admission: InputAdmission::new(parent_database),
                events,
                assembly,
                slots,
                debug_log,
                live: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// Interrupt or session end: stop every live child, mark active records
    /// interrupted and suppress their completion notifications.
    pub async fn terminate_all(&self, now: TimestampMs) {
        {
            let mut live = self
                .inner
                .live
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for entry in live.values_mut() {
                entry.terminating = true;
                entry.interrupt.store(true, Ordering::Relaxed);
            }
        }
        let _ = self.inner.runs.reconcile_interrupted(now).await;
    }

    /// A fresh owner reconciles records left active by a dead process.
    pub async fn reconcile(&self, now: TimestampMs) -> Result<usize, crate::agents::AgentsError> {
        let count = self.inner.runs.reconcile_interrupted(now).await?;
        if count > 0 {
            self.inner.debug_log.record(
                now,
                DebugEventKind::ChildLifecycle {
                    child_id: format!("reconciled:{count}"),
                    agent: "all".to_owned(),
                    disposition: "background".to_owned(),
                    phase: "reconciled".to_owned(),
                    model: None,
                    external: false,
                },
            );
        }
        Ok(count)
    }
}

#[async_trait]
impl ChildSpawner for ChildRegistry {
    async fn spawn(&self, request: ChildSpawnRequest) -> Result<ChildSpawnOutcome, ChildSpawnError> {
        let inner = Arc::clone(&self.inner);
        let (child_id, summary, interrupt, detach, completion) = prepare(&inner, &request).await?;
        let background = request.background;
        let external = request.backend != BUILTIN_BACKEND;
        let detach_id = child_id.clone();
        let run = Box::pin({
            let inner = Arc::clone(&inner);
            let interrupt = Arc::clone(&interrupt);
            let mut summary = summary.clone();
            async move {
                let cap =
                    SubagentsMaxConcurrentKey::resolve(&inner.assembly.configuration.get()).get()
                        as usize;
                inner.slots.acquire(cap).await;
                let now = current_timestamp();
                let output = if interrupt.load(Ordering::Relaxed) {
                    child_runner::ChildRunOutput {
                        state: TaskState::Interrupted,
                        report: String::new(),
                        usage: None,
                        database: None,
                    }
                } else {
                    let _ = inner
                        .runs
                        .set_state(&child_id, TaskState::Running, Some(now), None)
                        .await;
                    summary.state = TaskState::Running;
                    if let Some(entry) = inner
                        .live
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .get_mut(&child_id)
                    {
                        entry.summary.state = TaskState::Running;
                    }
                    inner.events.emit(SessionEvent::ChildUpdated {
                        child: summary.clone(),
                    });
                    inner.debug_log.record(
                        now,
                        DebugEventKind::ChildLifecycle {
                            child_id: child_id.as_str().to_owned(),
                            agent: summary.agent.clone(),
                            disposition: summary.disposition.as_str().to_owned(),
                            phase: "running".to_owned(),
                            model: (!summary.model.is_empty()).then(|| summary.model.clone()),
                            external,
                        },
                    );
                    if external {
                        external_runner::run(
                            &inner.assembly,
                            &request,
                            &child_id,
                            Arc::clone(&interrupt),
                            now,
                        )
                        .await
                    } else {
                        child_runner::run(
                            &inner.assembly,
                            &request,
                            &child_id,
                            Arc::clone(&interrupt),
                            now,
                        )
                        .await
                    }
                };
                completion::finish(&inner, &request, &child_id, output, now).await
            }
        });
        if background {
            tokio::spawn(run);
            return Ok(ChildSpawnOutcome::Running {
                summary,
                completion: crate::agents::ChildCompletion::new(completion),
            });
        }
        let mut run = run;
        loop {
            tokio::select! {
                result = &mut run => return Ok(ChildSpawnOutcome::Completed(result)),
                () = tokio::time::sleep(DETACH_POLL) => {
                    if detach.load(Ordering::Relaxed) {
                        let mut detached = summary.clone();
                        detached.disposition = ChildDisposition::Background;
                        let receiver = inner
                            .live
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .get(&detach_id)
                            .map(|entry| entry.completion.subscribe());
                        tokio::spawn(async move {
                            let _ = run.await;
                        });
                        return Ok(ChildSpawnOutcome::Running {
                            summary: detached,
                            completion: crate::agents::ChildCompletion::new(
                                receiver.unwrap_or_else(|| {
                                    tokio::sync::watch::channel(None).1
                                }),
                            ),
                        });
                    }
                }
            }
        }
    }

    fn detach_foreground(&self) -> bool {
        let mut live = self
            .inner
            .live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for entry in live.values_mut() {
            if entry.summary.disposition == ChildDisposition::Foreground {
                entry.detach.store(true, Ordering::Relaxed);
                entry.summary.disposition = ChildDisposition::Background;
                self.inner.events.emit(SessionEvent::ChildUpdated {
                    child: entry.summary.clone(),
                });
                self.inner.debug_log.record(
                    current_timestamp(),
                    DebugEventKind::ChildLifecycle {
                        child_id: entry.summary.child_id.as_str().to_owned(),
                        agent: entry.summary.agent.clone(),
                        disposition: entry.summary.disposition.as_str().to_owned(),
                        phase: "detached".to_owned(),
                        model: (!entry.summary.model.is_empty()).then(|| entry.summary.model.clone()),
                        external: false,
                    },
                );
                return true;
            }
        }
        false
    }

    fn interrupt_child(&self, child_id: &SessionId) -> bool {
        let mut live = self
            .inner
            .live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match live.get_mut(child_id) {
            Some(entry) => {
                entry.terminating = true;
                entry.interrupt.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    async fn active(&self) -> Vec<ChildSummary> {
        self.inner
            .runs
            .active()
            .await
            .map(|records| records.iter().map(ChildRunRecord::summary).collect())
            .unwrap_or_default()
    }

    async fn child_record(&self, child_id: &SessionId) -> Option<ChildRunRecord> {
        self.inner.runs.child(child_id).await.ok().flatten()
    }
}

async fn prepare(
    inner: &Inner,
    request: &ChildSpawnRequest,
) -> Result<
    (
        SessionId,
        ChildSummary,
        Arc<AtomicBool>,
        Arc<AtomicBool>,
        tokio::sync::watch::Receiver<Option<crate::agents::ChildRunResult>>,
    ),
    ChildSpawnError,
> {
    let configuration = inner.assembly.configuration.get();
    let backend_name =
        BackendName::parse(&request.backend).ok_or_else(|| ChildSpawnError::Failed {
            reason: format!("invalid backend {}", request.backend),
        })?;
    let backend = resolve_named_backend(&configuration, &backend_name, None).map_err(|error| {
        ChildSpawnError::Failed {
            reason: error.to_string(),
        }
    })?;
    let known = match &backend {
        DelegationBackend::Lh => crate::agents::builtin(&request.agent).is_some(),
        DelegationBackend::External(entry) => entry.name == request.agent,
    };
    if !known {
        return Err(ChildSpawnError::Failed {
            reason: format!("unknown agent {}", request.agent),
        });
    }
    let disposition = if request.background {
        ChildDisposition::Background
    } else {
        ChildDisposition::Foreground
    };
    let model = match &request.model {
        Some(model) => model.as_str().to_owned(),
        None => backend
            .external_entry()
            .map(|entry| entry.command.clone())
            .unwrap_or_default(),
    };
    let mut continuation = false;
    let child_id = match &request.child_id {
        Some(id) => {
            let record = inner
                .runs
                .child(id)
                .await
                .map_err(|error| ChildSpawnError::Failed {
                    reason: error.to_string(),
                })?
                .ok_or_else(|| ChildSpawnError::NotAChild {
                    child_id: id.clone(),
                })?;
            if record.backend != request.backend || record.agent != request.agent {
                new_child_id()?
            } else if record.state.is_active() {
                return Err(ChildSpawnError::Running {
                    child_id: id.clone(),
                });
            } else {
                inner
                    .runs
                    .restart(id, &request.label, disposition, &model)
                    .await
                    .map_err(|error| ChildSpawnError::Failed {
                        reason: error.to_string(),
                    })?;
                continuation = true;
                id.clone()
            }
        }
        None => new_child_id()?,
    };
    if !continuation {
        inner
            .runs
            .record(&ChildRunRecord {
                child_id: child_id.clone(),
                backend: request.backend.clone(),
                agent: request.agent.clone(),
                label: request.label.clone(),
                disposition,
                state: TaskState::Queued,
                model: model.clone(),
                native_session_id: None,
                created_at: request.now,
                started_at: None,
                ended_at: None,
            })
            .await
            .map_err(|error| ChildSpawnError::Failed {
                reason: error.to_string(),
            })?;
    }
    let interrupt = Arc::new(AtomicBool::new(false));
    let detach = Arc::new(AtomicBool::new(false));
    let (completion_sender, completion_receiver) = tokio::sync::watch::channel(None);
    let summary = ChildSummary {
        child_id: child_id.clone(),
        agent: request.agent.clone(),
        label: request.label.clone(),
        disposition,
        state: TaskState::Queued,
        model,
    };
    inner
        .live
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(
            child_id.clone(),
            LiveChild {
                summary: summary.clone(),
                interrupt: Arc::clone(&interrupt),
                detach: Arc::clone(&detach),
                terminating: false,
                completion: completion_sender,
            },
        );
    inner.events.emit(SessionEvent::ChildStarted {
        child: summary.clone(),
    });
    inner.debug_log.record(
        request.now,
        DebugEventKind::ChildLifecycle {
            child_id: child_id.as_str().to_owned(),
            agent: summary.agent.clone(),
            disposition: summary.disposition.as_str().to_owned(),
            phase: "queued".to_owned(),
            model: (!summary.model.is_empty()).then(|| summary.model.clone()),
            external: backend.is_external(),
        },
    );
    Ok((child_id, summary, interrupt, detach, completion_receiver))
}

fn new_child_id() -> Result<SessionId, ChildSpawnError> {
    SessionId::new(format!("c-{}", uuid::Uuid::new_v4().simple())).map_err(|error| {
        ChildSpawnError::Failed {
            reason: error.to_string(),
        }
    })
}