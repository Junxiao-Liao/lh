//! The session bridge: owns a runner, admits input, runs turns on a task and
//! forwards live events and turn outcomes to the app loop. An idle session has
//! no turn task; interruption requests the shared flag.

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::{
    Interrupt, SessionCapabilities, SessionId, SessionRunner, SubmitHandle, TimestampMs,
    TurnLoopError, bootstrap,
};
use tokio::sync::mpsc;

use crate::app::state::{EngineMessage, TurnOutcome};

pub fn now_ms() -> TimestampMs {
    TimestampMs(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0),
    )
}

pub struct SessionBridge {
    id: String,
    runner: Arc<SessionRunner>,
    interrupt: Interrupt,
    submit: SubmitHandle,
    engine_tx: mpsc::UnboundedSender<EngineMessage>,
    turn_running: Arc<AtomicBool>,
}

impl SessionBridge {
    pub async fn open(
        workspace_root: &Path,
        project: bootstrap::ProjectDatabase,
        id: &SessionId,
        capabilities: SessionCapabilities,
        engine_tx: mpsc::UnboundedSender<EngineMessage>,
    ) -> Result<Self, String> {
        let runner = bootstrap::open_runner(workspace_root, project, id, capabilities, now_ms())
            .await
            .map_err(|error| error.to_string())?;
        let interrupt = runner.interrupt();
        let submit = runner.submit_handle();
        Ok(Self {
            id: id.as_str().to_owned(),
            runner: Arc::new(runner),
            interrupt,
            submit,
            engine_tx,
            turn_running: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn runner(&self) -> &Arc<SessionRunner> {
        &self.runner
    }

    pub fn is_turn_running(&self) -> bool {
        self.turn_running.load(Ordering::SeqCst)
    }

    pub fn interrupt(&self) {
        self.interrupt.request();
    }

    /// Start a turn when none runs and input or a task notification waits.
    /// Background completion admits its notification durably; this drains it
    /// without the user typing, closing the race with a turn just ending.
    pub async fn ensure_turn(&self) {
        if self.turn_running.load(Ordering::SeqCst) {
            return;
        }
        if !self.runner.has_pending_input().await {
            return;
        }
        if self
            .turn_running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            self.spawn_turn();
        }
    }

    /// Admits input durably and starts a turn task when none is running. Input
    /// admitted mid-turn is claimed by the running loop at its next boundary.
    pub async fn submit(&self, text: &str) -> Result<(), String> {
        self.submit
            .submit(text, now_ms())
            .await
            .map_err(|error| error.to_string())?;
        if self
            .turn_running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            self.spawn_turn();
        }
        Ok(())
    }

    fn spawn_turn(&self) {
        let runner = Arc::clone(&self.runner);
        let engine_tx = self.engine_tx.clone();
        let session = self.id.clone();
        let turn_running = Arc::clone(&self.turn_running);
        tokio::spawn(async move {
            let mut clock = now_ms;
            let outcome = match runner.run_turns(&mut clock).await {
                Ok(turns) => TurnOutcome::Completed(turns.len()),
                Err(TurnLoopError::Interrupted) => TurnOutcome::Interrupted,
                Err(error) => TurnOutcome::Failed(error.to_string()),
            };
            turn_running.store(false, Ordering::SeqCst);
            #[cfg(feature = "bundled")]
            let sandbox_summary = runner.sandbox_cached_range().map(|range| range.summary());
            #[cfg(not(feature = "bundled"))]
            let sandbox_summary = None;
            let _ = engine_tx.send(EngineMessage::TurnFinished {
                session,
                outcome,
                sandbox_summary,
            });
        });
    }

    pub async fn close(&self) {
        self.runner.end_session().await;
    }
}