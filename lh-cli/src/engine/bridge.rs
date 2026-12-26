use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::api::models::{ProviderErrorKind, RequestPause};
use lh_core::api::session::{
    Interrupt, SessionCapabilities, SessionRunner, SubmitHandle, TurnLoopError,
};
use lh_core::api::storage::{SessionId, TimestampMs};
use lh_core::bootstrap;
use tokio::sync::mpsc;

use crate::app::state::{EngineMessage, TurnOutcome};

pub fn now_ms() -> TimestampMs {
    TimestampMs(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_millis() as i64),
    )
}

pub fn unix_ms() -> u64 {
    now_ms().0.unsigned_abs()
}

pub fn request_pause_text(pause: &RequestPause) -> String {
    rust_i18n::t!(
        crate::strings::REQUEST_PAUSED,
        reason = pause.reason.as_str(),
        time = crate::cli_ui::format_elapsed(pause.delay)
    )
    .to_string()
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
        let runner = Box::pin(bootstrap::open_runner(
            workspace_root,
            project,
            id,
            capabilities,
            now_ms(),
        ))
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

    pub fn runner(&self) -> &Arc<SessionRunner> {
        &self.runner
    }

    pub fn is_turn_running(&self) -> bool {
        self.turn_running.load(Ordering::SeqCst)
    }

    pub fn interrupt(&self) {
        self.interrupt.request();
    }

    pub fn reset_interrupt(&self) {
        self.interrupt.reset();
    }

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
            self.interrupt.reset();
            self.spawn_turn();
        }
    }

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
            self.interrupt.reset();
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
            let outcome = match Box::pin(runner.run_turns(&mut clock)).await {
                Ok(_) => TurnOutcome::Completed,
                Err(TurnLoopError::Interrupted) => TurnOutcome::Interrupted,
                Err(error) => TurnOutcome::Failed(describe_failure(&error)),
            };
            turn_running.store(false, Ordering::SeqCst);
            let sandbox_summary = cached_sandbox_summary(&runner);
            let _ = engine_tx.send(EngineMessage::TurnFinished {
                session,
                outcome,
                sandbox_summary,
            });
        });
    }

    pub async fn close(&self) {
        self.interrupt.request();
        self.runner.terminate_background(now_ms()).await;
        Box::pin(self.runner.end_session()).await;
    }
}

fn describe_failure(error: &TurnLoopError) -> String {
    match error {
        TurnLoopError::Provider(provider) if provider.kind == ProviderErrorKind::Authentication => {
            format!("{error}\n{}", rust_i18n::t!("app.sign_in_again"))
        }
        _ => error.to_string(),
    }
}

#[cfg(feature = "bundled")]
fn cached_sandbox_summary(runner: &SessionRunner) -> Option<String> {
    runner.sandbox_cached_range().map(|range| range.summary())
}

#[cfg(not(feature = "bundled"))]
fn cached_sandbox_summary(_runner: &SessionRunner) -> Option<String> {
    None
}
