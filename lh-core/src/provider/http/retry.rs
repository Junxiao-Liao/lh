use std::time::Duration;

use rust_i18n::t;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::provider::{ProviderError, RequestPause, RetryPatience, strings::TRY_AGAIN_IN};

const FIRST_PAUSE: Duration = Duration::from_millis(500);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);
const LONGEST_OUTAGE: Duration = Duration::from_secs(60 * 60);
const LONGEST_BRIEF_OUTAGE: Duration = Duration::from_secs(10);
const MOST_BROKEN_ANSWERS: u32 = 4;

pub(crate) struct FailedAttempt {
    pub error: ProviderError,
    pub retry_after: Option<Duration>,
}

impl From<ProviderError> for FailedAttempt {
    fn from(error: ProviderError) -> Self {
        Self {
            error,
            retry_after: None,
        }
    }
}

pub(crate) struct Retries {
    longest_outage: Duration,
    failing_since: Option<Instant>,
    failures: u32,
    broken_answers: u32,
}

impl Retries {
    pub(crate) fn new(patience: RetryPatience) -> Self {
        Self {
            longest_outage: match patience {
                RetryPatience::Outage => LONGEST_OUTAGE,
                RetryPatience::Brief => LONGEST_BRIEF_OUTAGE,
            },
            failing_since: None,
            failures: 0,
            broken_answers: 0,
        }
    }

    pub(crate) async fn pause_after(
        &mut self,
        failure: FailedAttempt,
        answer_started: bool,
        on_pause: &(dyn Fn(RequestPause) + Send + Sync),
        cancel: &CancellationToken,
    ) -> Result<(), ProviderError> {
        let provider = failure.error.provider.clone().unwrap_or_default();
        let pause = self.next_pause(failure, answer_started)?;
        let delay = pause.delay;
        on_pause(pause);
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(ProviderError::cancelled(provider)),
            _ = tokio::time::sleep(delay) => Ok(()),
        }
    }

    fn next_pause(
        &mut self,
        failure: FailedAttempt,
        answer_started: bool,
    ) -> Result<RequestPause, ProviderError> {
        let FailedAttempt { error, retry_after } = failure;
        if !error.is_retryable() {
            return Err(error);
        }
        if answer_started {
            self.broken_answers += 1;
            self.failures = 0;
            self.failing_since = None;
        }
        self.failures += 1;
        let failing_for = self
            .failing_since
            .get_or_insert_with(Instant::now)
            .elapsed();
        let delay = growing_pause(self.failures).max(retry_after.unwrap_or_default());
        let ends_in_time = failing_for.saturating_add(delay) <= self.longest_outage;
        if self.broken_answers < MOST_BROKEN_ANSWERS && ends_in_time {
            return Ok(RequestPause {
                reason: error.message,
                delay,
            });
        }
        Err(match retry_after {
            Some(wait) => ProviderError {
                message: t!(
                    TRY_AGAIN_IN,
                    detail = error.message.as_str(),
                    time = hours_and_minutes(wait)
                )
                .to_string(),
                ..error
            },
            None => error,
        })
    }
}

fn growing_pause(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    FIRST_PAUSE
        .saturating_mul(1 << doublings)
        .min(LONGEST_PAUSE)
}

fn hours_and_minutes(wait: Duration) -> String {
    let seconds = wait.as_secs().max(1);
    let minutes = seconds.div_ceil(60);
    match (minutes / 60, minutes % 60) {
        _ if seconds < 60 => format!("{seconds}s"),
        (0, minutes) => format!("{minutes}m"),
        (hours, 0) => format!("{hours}h"),
        (hours, minutes) => format!("{hours}h {minutes}m"),
    }
}
