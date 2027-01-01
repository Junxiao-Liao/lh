use rust_i18n::t;
use std::{
    panic::AssertUnwindSafe,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use futures_util::FutureExt;
use tokio::task::AbortHandle;

use crate::{
    agents::{
        BUILTIN_BACKEND, ChildCancelScope, ChildRunRecord, ChildRunResult, ChildSpawnError,
        ChildSpawnRequest,
    },
    session::{
        children::{
            CHILD_ID_PREFIX,
            child_runner::{self, ChildExecutionSlots},
            completion,
        },
        turn_loop::InterruptSignal,
    },
    session_debug_log::DebugEventKind,
    session_events::{ChildDisposition, ChildSummary, SessionEvent, TaskState},
    store::SessionId,
    tools::tasks::current_timestamp,
};

use super::{CLEANUP_GRACE, Inner, LiveChild, SHUTDOWN_GRACE};

pub(super) struct PreparedChild {
    pub(super) child_id: SessionId,
    pub(super) summary: ChildSummary,
    pub(super) interrupt: Arc<InterruptSignal>,
    pub(super) detach: Arc<AtomicBool>,
    pub(super) slots: ChildExecutionSlots,
    pub(super) completion: tokio::sync::watch::Receiver<Option<ChildRunResult>>,
    pub(super) generation: u64,
}

enum RunWait {
    Finished(child_runner::ChildRunOutput),
    Cancelled,
}

pub(super) fn spawn_run(
    inner: Arc<Inner>,
    request: ChildSpawnRequest,
    prepared: PreparedChild,
) -> AbortHandle {
    let finish_request = request.clone();
    let finish_child_id = prepared.child_id.clone();
    let generation = prepared.generation;
    let finish_inner = Arc::clone(&inner);
    let supervised = async move {
        let task = Box::pin(run_child_task(inner, request, prepared));
        match AssertUnwindSafe(task).catch_unwind().await {
            Ok(result) => result,
            Err(_) => {
                completion::finish(
                    &finish_inner,
                    &finish_request,
                    &finish_child_id,
                    child_runner::ChildRunOutput {
                        state: TaskState::Failed,
                        report: t!(crate::session::strings::CHILD_TASK_PANICKED).to_string(),
                        failure_reason: Some(
                            t!(crate::session::strings::CHILD_TASK_PANICKED).to_string(),
                        ),
                        resumable: finish_request.resuming
                            || finish_inner.live_database(&finish_child_id).is_some(),
                        usage: None,
                        database: finish_inner.live_database(&finish_child_id),
                    },
                    current_timestamp(),
                    generation,
                )
                .await
            }
        }
    };
    let handle = tokio::spawn(supervised);
    handle.abort_handle()
}

async fn run_child_task(
    inner: Arc<Inner>,
    request: ChildSpawnRequest,
    prepared: PreparedChild,
) -> ChildRunResult {
    let child_id = prepared.child_id;
    let mut summary = prepared.summary;
    let interrupt = prepared.interrupt;
    let detach = prepared.detach;
    let slots = prepared.slots;
    let generation = prepared.generation;
    let now = current_timestamp();
    let caller_cancelled =
        request.cancel_scope == ChildCancelScope::CallerTurn && request.cancel.is_cancelled();
    let output = if interrupt.is_requested() || caller_cancelled {
        interrupt.request();
        child_runner::ChildRunOutput {
            state: TaskState::Interrupted,
            report: String::new(),
            failure_reason: Some(t!(crate::session::strings::CHILD_CANCELLED).to_string()),
            resumable: request.resuming,
            usage: None,
            database: None,
        }
    } else {
        mark_child_running(&inner, &child_id, &mut summary, generation, now).await;
        await_child_run(ChildRunContext {
            inner: &inner,
            request: &request,
            child_id: &child_id,
            interrupt,
            detach,
            slots,
            now,
        })
        .await
    };
    completion::finish(
        &inner,
        &request,
        &child_id,
        output,
        current_timestamp(),
        generation,
    )
    .await
}

async fn mark_child_running(
    inner: &Inner,
    child_id: &SessionId,
    summary: &mut ChildSummary,
    generation: u64,
    now: crate::store::TimestampMs,
) {
    let _ = inner
        .runs
        .set_state(child_id, TaskState::Running, Some(now), None)
        .await;
    summary.state = TaskState::Running;
    if let Some(entry) = inner
        .live
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get_mut(child_id)
        .filter(|entry| entry.generation == generation)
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
        },
    );
}

struct ChildRunContext<'a> {
    inner: &'a Inner,
    request: &'a ChildSpawnRequest,
    child_id: &'a SessionId,
    interrupt: Arc<InterruptSignal>,
    detach: Arc<AtomicBool>,
    slots: ChildExecutionSlots,
    now: crate::store::TimestampMs,
}

async fn await_child_run(ctx: ChildRunContext<'_>) -> child_runner::ChildRunOutput {
    let run = Box::pin(child_runner::run(
        &ctx.inner.assembly,
        ctx.request,
        ctx.child_id,
        Arc::clone(&ctx.interrupt),
        ctx.slots.clone(),
        ctx.now,
    ));
    tokio::pin!(run);
    let interrupt_cancel = ctx.interrupt.token();
    let caller_cancel = ctx.request.cancel.clone();
    let mut watch_caller = ctx.request.cancel_scope == ChildCancelScope::CallerTurn;
    let wait = loop {
        tokio::select! {
            biased;
            _ = interrupt_cancel.cancelled() => {
                break RunWait::Cancelled;
            }
            _ = caller_cancel.cancelled(), if watch_caller => {
                if ctx.detach.load(Ordering::Acquire) {
                    watch_caller = false;
                } else {
                    ctx.interrupt.request();
                    break RunWait::Cancelled;
                }
            }
            output = &mut run => {
                break RunWait::Finished(output);
            }
        }
    };
    match wait {
        RunWait::Finished(output) => output,
        RunWait::Cancelled => match tokio::time::timeout(SHUTDOWN_GRACE, &mut run).await {
            Ok(output) => output,
            Err(_) => {
                if !ctx.slots.ended.swap(true, Ordering::AcqRel)
                    && let Some(runner) = ctx.slots.runner.get()
                {
                    let _ =
                        tokio::time::timeout(CLEANUP_GRACE, Box::pin(runner.end_session())).await;
                }
                let database = ctx.slots.cached_database();
                let resumable = database.is_some() || ctx.request.resuming;
                child_runner::ChildRunOutput {
                    state: TaskState::Interrupted,
                    report: String::new(),
                    failure_reason: Some(t!(crate::session::strings::CHILD_CANCELLED).to_string()),
                    resumable,
                    usage: None,
                    database,
                }
            }
        },
    }
}

pub(super) async fn prepare(
    inner: &Inner,
    request: &ChildSpawnRequest,
) -> Result<PreparedChild, ChildSpawnError> {
    if crate::agents::builtin(&request.agent).is_none() {
        return Err(ChildSpawnError::Failed {
            reason: t!(
                crate::session::strings::UNKNOWN_AGENT,
                agent = request.agent.as_str()
            )
            .to_string(),
        });
    }
    let disposition = if request.background {
        ChildDisposition::Background
    } else {
        ChildDisposition::Foreground
    };
    let model = request.model.as_str().to_owned();
    let (child_id, continuation, attempt) =
        resolve_child_run_id(inner, request, disposition, &model).await?;
    if !continuation {
        record_new_child(inner, request, &child_id, disposition, &model).await?;
    }
    let interrupt = Arc::new(InterruptSignal::child_of(&inner.session_cancel));
    let detach = Arc::new(AtomicBool::new(false));
    let slots = ChildExecutionSlots::new();
    let (completion_sender, completion_receiver) = tokio::sync::watch::channel(None);
    let summary = ChildSummary {
        child_id: child_id.clone(),
        agent: request.agent.clone(),
        label: request.label.clone(),
        disposition,
        state: TaskState::Queued,
        model,
        attempt,
        failure_reason: None,
        resumable: continuation,
    };
    let generation = inner.next_generation.fetch_add(1, Ordering::Relaxed);
    inner
        .live
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(
            child_id.clone(),
            LiveChild {
                summary: summary.clone(),
                interrupt: Arc::clone(&interrupt),
                detach: Arc::clone(&detach),
                cancel_scope: request.cancel_scope,
                notify_parent: request.notify_parent,
                terminating: false,
                completion: completion_sender,
                completion_rx: completion_receiver.clone(),
                slots: slots.clone(),
                abort: None,
                generation,
            },
        );
    inner.events.emit(SessionEvent::ChildStarted {
        child: summary.clone(),
    });
    inner.debug_log.record(
        current_timestamp(),
        DebugEventKind::ChildLifecycle {
            child_id: child_id.as_str().to_owned(),
            agent: summary.agent.clone(),
            disposition: summary.disposition.as_str().to_owned(),
            phase: "queued".to_owned(),
            model: (!summary.model.is_empty()).then(|| summary.model.clone()),
        },
    );
    Ok(PreparedChild {
        child_id,
        summary,
        interrupt,
        detach,
        slots,
        completion: completion_receiver,
        generation,
    })
}

async fn record_new_child(
    inner: &Inner,
    request: &ChildSpawnRequest,
    child_id: &SessionId,
    disposition: ChildDisposition,
    model: &str,
) -> Result<(), ChildSpawnError> {
    inner
        .runs
        .record(&ChildRunRecord {
            child_id: child_id.clone(),
            backend: BUILTIN_BACKEND.to_owned(),
            agent: request.agent.clone(),
            label: request.label.clone(),
            disposition,
            state: TaskState::Queued,
            model: model.to_owned(),
            native_session_id: None,
            attempt: 1,
            failure_reason: None,
            resumable: false,
            created_at: request.now,
            started_at: None,
            ended_at: None,
        })
        .await
        .map_err(|error| ChildSpawnError::Failed {
            reason: error.to_string(),
        })
}

async fn resolve_child_run_id(
    inner: &Inner,
    request: &ChildSpawnRequest,
    disposition: ChildDisposition,
    model: &str,
) -> Result<(SessionId, bool, u32), ChildSpawnError> {
    let Some(id) = &request.child_id else {
        let child_id = match &request.new_child_id {
            Some(child_id) => child_id.clone(),
            None => new_child_id()?,
        };
        return Ok((child_id, false, 1));
    };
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
    if record.backend != BUILTIN_BACKEND {
        return Err(ChildSpawnError::LegacyBackend {
            child_id: id.clone(),
        });
    }
    if record.agent != request.agent {
        return Err(ChildSpawnError::AgentMismatch {
            child_id: id.clone(),
            requested: request.agent.clone(),
            actual: record.agent,
        });
    }
    if record.state.is_active() {
        return Err(ChildSpawnError::Running {
            child_id: id.clone(),
        });
    }
    if !record.resumable
        && !matches!(
            record.state,
            TaskState::Completed | TaskState::Failed | TaskState::Interrupted
        )
    {
        return Err(ChildSpawnError::NotResumable {
            child_id: id.clone(),
            state: record.state,
        });
    }
    let attempt = inner
        .runs
        .restart(id, &request.label, disposition, model)
        .await
        .map_err(|error| ChildSpawnError::Failed {
            reason: error.to_string(),
        })?;
    Ok((id.clone(), true, attempt))
}

pub(super) fn new_child_id() -> Result<SessionId, ChildSpawnError> {
    SessionId::new(format!(
        "{CHILD_ID_PREFIX}{}",
        uuid::Uuid::new_v4().simple()
    ))
    .map_err(|error| ChildSpawnError::Failed {
        reason: error.to_string(),
    })
}
