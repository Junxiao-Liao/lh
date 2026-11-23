//! Drives one prompt turn over a negotiated adapter connection: opens or
//! reattaches the harness session, sends the brief, waits for completion and
//! honors interruption. v1 keeps the prompt request pending for the whole
//! turn; v2 accepts the prompt and completes on the idle state update.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use agent_client_protocol::{Agent, Error, schema::ProtocolVersion, v1, v2};
use rust_i18n::t;

use crate::session_events::TaskState;

use super::{
    client::ExternalTurnOutput,
    report_projection::{V2TextProjection, v2_active_state, v2_idle_stop, v1_chunk_text},
    strings::{NO_REATTACH, TRANSPORT_LOST, V2_SESSION_UNAVAILABLE},
};

const INTERRUPT_POLL: Duration = Duration::from_millis(50);

/// Shared update collection for one turn. The notification handlers apply
/// updates here; report text accumulates only after the prompt is sent, so
/// replayed history from a v1 load never enters the report.
pub(super) struct TurnCollector {
    collecting: AtomicBool,
    observed_active: AtomicBool,
    v1_text: Mutex<String>,
    v2_projection: Mutex<V2TextProjection>,
    idle: tokio::sync::watch::Sender<Option<Option<v2::schema::StopReason>>>,
}

impl TurnCollector {
    pub(super) fn new() -> Self {
        Self {
            collecting: AtomicBool::new(false),
            observed_active: AtomicBool::new(false),
            v1_text: Mutex::new(String::new()),
            v2_projection: Mutex::new(V2TextProjection::default()),
            idle: tokio::sync::watch::channel(None).0,
        }
    }

    pub(super) fn start_collecting(&self) {
        self.observed_active.store(false, Ordering::Relaxed);
        // send_replace stores even before a receiver subscribes: the idle
        // update can arrive before the wait loop creates its receiver.
        self.idle.send_replace(None);
        self.collecting.store(true, Ordering::Relaxed);
    }

    pub(super) fn apply_v1(&self, update: &v1::schema::SessionUpdate) {
        if !self.collecting.load(Ordering::Relaxed) {
            return;
        }
        if let Some(text) = v1_chunk_text(update) {
            self.lock(&self.v1_text).push_str(&text);
        }
    }

    pub(super) fn apply_v2(&self, update: &v2::schema::SessionUpdate) {
        if v2_active_state(update) {
            self.observed_active.store(true, Ordering::Relaxed);
        }
        if let Some(stop) = v2_idle_stop(update) {
            self.idle.send_replace(Some(stop));
        }
        if self.collecting.load(Ordering::Relaxed) {
            self.lock(&self.v2_projection).apply(update);
        }
    }

    pub(super) fn report_v1(&self) -> String {
        self.lock(&self.v1_text).clone()
    }

    pub(super) fn report_v2(&self) -> String {
        self.lock(&self.v2_projection).text()
    }

    /// The report of whichever protocol version ran this turn.
    pub(super) fn report(&self) -> String {
        let v1 = self.report_v1();
        if v1.is_empty() { self.report_v2() } else { v1 }
    }

    pub(super) fn observed_active(&self) -> bool {
        self.observed_active.load(Ordering::Relaxed)
    }

    pub(super) fn idle_receiver(&self) -> tokio::sync::watch::Receiver<Option<Option<v2::schema::StopReason>>> {
        self.idle.subscribe()
    }

    fn lock<'a, T>(&self, mutex: &'a Mutex<T>) -> std::sync::MutexGuard<'a, T> {
        mutex
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub(super) struct TurnFacts {
    pub workspace_root: std::path::PathBuf,
    pub task: String,
    pub native_session_id: Option<String>,
    pub interrupt: Arc<AtomicBool>,
    pub collector: Arc<TurnCollector>,
    pub native_id: tokio::sync::watch::Sender<Option<String>>,
}

pub(super) async fn drive_v1(
    connection: v1::ConnectionTo<Agent>,
    facts: &TurnFacts,
) -> Result<ExternalTurnOutput, Error> {
    if facts.interrupt.load(Ordering::Relaxed) {
        return Ok(interrupted());
    }
    let initialized = connection
        .send_request(v1::schema::InitializeRequest::new(ProtocolVersion::V1))
        .block_task()
        .await?;
    let session_id = open_v1_session(&connection, facts, &initialized).await?;
    let _ = facts.native_id.send(Some(session_id.0.to_string()));
    facts.collector.start_collecting();
    let prompt = connection
        .send_request(v1::schema::PromptRequest::new(
            session_id.clone(),
            vec![v1::schema::ContentBlock::Text(v1::schema::TextContent::new(
                facts.task.clone(),
            ))],
        ))
        .block_task();
    let cancel_session = session_id.clone();
    let response = wait_with_interrupt(prompt, &facts.interrupt, move || {
        connection.send_notification(v1::schema::CancelNotification::new(
            cancel_session.clone(),
        ))
    })
    .await?;
    Ok(match response.stop_reason {
        v1::schema::StopReason::Cancelled => ExternalTurnOutput {
            state: TaskState::Interrupted,
            report: facts.collector.report_v1(),
        },
        _ => ExternalTurnOutput {
            state: TaskState::Completed,
            report: facts.collector.report_v1(),
        },
    })
}

async fn open_v1_session(
    connection: &v1::ConnectionTo<Agent>,
    facts: &TurnFacts,
    initialized: &v1::schema::InitializeResponse,
) -> Result<v1::schema::SessionId, Error> {
    let Some(native) = &facts.native_session_id else {
        let response = connection
            .send_request(v1::schema::NewSessionRequest::new(
                facts.workspace_root.clone(),
            ))
            .block_task()
            .await?;
        return Ok(response.session_id);
    };
    let session_id = v1::schema::SessionId::new(native.clone());
    let capabilities = &initialized.agent_capabilities;
    if capabilities.session_capabilities.resume.is_some() {
        connection
            .send_request(v1::schema::ResumeSessionRequest::new(
                session_id.clone(),
                facts.workspace_root.clone(),
            ))
            .block_task()
            .await?;
        Ok(session_id)
    } else if capabilities.load_session {
        connection
            .send_request(v1::schema::LoadSessionRequest::new(
                session_id.clone(),
                facts.workspace_root.clone(),
            ))
            .block_task()
            .await?;
        Ok(session_id)
    } else {
        Err(Error::invalid_request().data(t!(NO_REATTACH).to_string()))
    }
}

pub(super) async fn drive_v2(
    connection: v2::ConnectionTo<Agent>,
    facts: &TurnFacts,
) -> Result<ExternalTurnOutput, Error> {
    if facts.interrupt.load(Ordering::Relaxed) {
        return Ok(interrupted());
    }
    let initialized = match connection
        .send_initialize(v2::schema::InitializeRequest::new(
            ProtocolVersion::V2,
            v2::schema::Implementation::new("lh", env!("CARGO_PKG_VERSION")),
        ))
        .block_task()
        .await?
    {
        v2::InitializeOutcome::Initialized(response) => response,
        v2::InitializeOutcome::LowerVersion(_) => {
            return Err(Error::internal_error()
                .data("the adapter selected a lower protocol version without a v1 fallback"));
        }
        _ => {
            return Err(Error::internal_error()
                .data("the adapter returned an unrecognized initialize outcome"));
        }
    };
    if initialized.capabilities.session.is_none() {
        return Err(Error::invalid_params().data(t!(V2_SESSION_UNAVAILABLE).to_string()));
    }
    let session_id = open_v2_session(&connection, facts).await?;
    let _ = facts.native_id.send(Some(session_id.0.to_string()));
    facts.collector.start_collecting();
    connection
        .send_request(v2::schema::PromptRequest::new(
            session_id.clone(),
            vec![v2::schema::ContentBlock::Text(v2::schema::TextContent::new(
                facts.task.clone(),
            ))],
        ))
        .block_task()
        .await?;
    let stop = wait_for_idle(&connection, facts, &session_id).await?;
    let report = facts.collector.report_v2();
    Ok(match stop {
        Some(v2::schema::StopReason::Cancelled) => ExternalTurnOutput {
            state: TaskState::Interrupted,
            report,
        },
        Some(v2::schema::StopReason::Error(_)) => ExternalTurnOutput {
            state: TaskState::Failed,
            report,
        },
        _ => ExternalTurnOutput {
            state: TaskState::Completed,
            report,
        },
    })
}

async fn open_v2_session(
    connection: &v2::ConnectionTo<Agent>,
    facts: &TurnFacts,
) -> Result<v2::schema::SessionId, Error> {
    let cwd = v2::schema::AbsolutePath::new(facts.workspace_root.clone());
    match &facts.native_session_id {
        Some(native) => {
            let session_id = v2::schema::SessionId::new(native.clone());
            connection
                .send_request(v2::schema::ResumeSessionRequest::new(
                    session_id.clone(),
                    cwd,
                ))
                .block_task()
                .await?;
            Ok(session_id)
        }
        None => {
            let response = connection
                .send_request(v2::schema::NewSessionRequest::new(cwd))
                .block_task()
                .await?;
            Ok(response.session_id)
        }
    }
}

/// v2 completion: the idle state after foreground work was observed active.
/// Transport loss while waiting fails closed instead of hanging.
async fn wait_for_idle(
    connection: &v2::ConnectionTo<Agent>,
    facts: &TurnFacts,
    session_id: &v2::schema::SessionId,
) -> Result<Option<v2::schema::StopReason>, Error> {
    let mut idle = facts.collector.idle_receiver();
    let mut tick = tokio::time::interval(INTERRUPT_POLL);
    let mut cancelled = false;
    loop {
        // The idle update may arrive before this loop starts; a watch
        // receiver only signals later changes, so check the current value.
        let value = idle.borrow_and_update().clone();
        if let Some(stop) = value
            && facts.collector.observed_active()
        {
            return Ok(stop);
        }
        tokio::select! {
            changed = idle.changed() => {
                if changed.is_err() {
                    return Err(Error::internal_error().data(t!(TRANSPORT_LOST).to_string()));
                }
            }
            _ = connection.terminated() => {
                return Err(Error::internal_error().data(t!(TRANSPORT_LOST).to_string()));
            }
            _ = tick.tick() => {
                if facts.interrupt.load(Ordering::Relaxed) && !cancelled {
                    connection.send_notification(v2::schema::CancelSessionNotification::new(
                        session_id.clone(),
                    ))?;
                    cancelled = true;
                }
            }
        }
    }
}

/// Awaits a pending request while polling the interrupt flag; the first
/// observed interrupt sends the cancellation once and keeps awaiting the
/// request's own resolution.
async fn wait_with_interrupt<F, T>(
    future: F,
    interrupt: &AtomicBool,
    on_interrupt: impl Fn() -> Result<(), Error>,
) -> Result<T, Error>
where
    F: Future<Output = Result<T, Error>>,
{
    tokio::pin!(future);
    let mut tick = tokio::time::interval(INTERRUPT_POLL);
    let mut cancelled = false;
    loop {
        tokio::select! {
            result = &mut future => return result,
            _ = tick.tick() => {
                if interrupt.load(Ordering::Relaxed) && !cancelled {
                    on_interrupt()?;
                    cancelled = true;
                }
            }
        }
    }
}

fn interrupted() -> ExternalTurnOutput {
    ExternalTurnOutput {
        state: TaskState::Interrupted,
        report: String::new(),
    }
}