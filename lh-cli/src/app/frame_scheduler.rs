use std::time::Duration;

use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at};

use super::state::{AppState, Overlay};

const ANIMATION_INTERVAL: Duration = Duration::from_millis(120);

pub(super) struct FrameScheduler {
    animation: Option<Interval>,
}

impl FrameScheduler {
    pub(super) fn new() -> Self {
        Self { animation: None }
    }

    pub(super) fn sync_animation(&mut self, state: &AppState) {
        if needs_animation(state) {
            if self.animation.is_none() {
                let mut ticker =
                    interval_at(Instant::now() + ANIMATION_INTERVAL, ANIMATION_INTERVAL);
                ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
                self.animation = Some(ticker);
            }
        } else {
            self.animation = None;
        }
    }

    pub(super) async fn next_wakeup(&mut self, state: &AppState) {
        self.sync_animation(state);
        let deadline = next_deadline_instant(state);
        match (&mut self.animation, deadline) {
            (Some(ticker), Some(until)) => {
                tokio::select! {
                    _ = ticker.tick() => {}
                    _ = tokio::time::sleep_until(until) => {}
                }
            }
            (Some(ticker), None) => {
                ticker.tick().await;
            }
            (None, Some(until)) => {
                tokio::time::sleep_until(until).await;
            }
            (None, None) => {
                std::future::pending::<()>().await;
            }
        }
    }
}

pub(super) fn needs_animation(state: &AppState) -> bool {
    let session_busy = state.sessions.values().any(|session| {
        session.opening
            || session.is_working()
            || session
                .tasks
                .iter()
                .any(|task| task.state == lh_core::api::session::TaskState::Running)
            || session
                .children
                .iter()
                .any(|child| child.state == lh_core::api::session::TaskState::Running)
    });
    let btw_streaming = matches!(
        state.active_overlay(),
        Some(Overlay::Btw(overlay)) if overlay.pending
    );
    session_busy || btw_streaming
}

pub(super) fn next_deadline_ms(state: &AppState, now_ms: u64) -> Option<u64> {
    let toast_deadline = state
        .toast
        .as_ref()
        .filter(|toast| !toast.kind.is_problem())
        .and_then(|toast| toast.expires_at_ms);
    let request_deadline = state.user_requests.grace_deadline_ms(now_ms);
    match (toast_deadline, request_deadline) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn next_deadline_instant(state: &AppState) -> Option<Instant> {
    let now_ms = crate::engine::now_ms().0.max(0) as u64;
    let deadline_ms = next_deadline_ms(state, now_ms)?;
    let remaining_ms = deadline_ms.saturating_sub(now_ms);
    Some(Instant::now() + Duration::from_millis(remaining_ms))
}
