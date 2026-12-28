use std::time::{Duration, Instant};

use rust_i18n::t;

use super::named_errors::names_short_quota;
use crate::provider::{ProviderError, ProviderErrorKind, RetryPatience, strings::TRY_AGAIN_IN};

const FIRST_PAUSE: Duration = Duration::from_millis(500);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);
const LONGEST_PAUSE_AT_A_NAMED_TIME: Duration = Duration::from_secs(10);
const PAUSE_AT_A_RATE_LIMIT: Duration = Duration::from_secs(2);
const PAUSE_AT_A_LIMIT_PER_MINUTE: Duration = Duration::from_secs(10);
const LONGEST_OUTAGE: Duration = Duration::from_secs(60 * 60);
const LONGEST_OUTAGE_AT_A_FULL_CONTEXT: Duration = Duration::from_secs(120);
const LONGEST_BRIEF_OUTAGE: Duration = Duration::from_secs(10);
const MOST_BROKEN_ANSWERS: u32 = 4;
const SMALLEST_SHARE_OF_A_PAUSE: f64 = 0.75;
const SPREAD_OF_A_PAUSE: f64 = 0.5;
const SPREAD_AFTER_A_NAMED_TIME: f64 = 0.15;

pub(super) struct Failure<'a> {
    pub error: &'a ProviderError,
    pub answer_started: bool,
    pub at: Instant,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct RetryState {
    failing_since: Option<Instant>,
    failures: u32,
    broken_answers: u32,
}

impl RetryState {
    pub(super) fn after(self, failure: &Failure<'_>) -> Self {
        Self {
            failing_since: self.failing_since.or(Some(failure.at)),
            failures: if failure.answer_started {
                1
            } else {
                self.failures + 1
            },
            broken_answers: self.broken_answers + u32::from(failure.answer_started),
        }
    }

    pub(super) fn next_pause(
        &self,
        failure: &Failure<'_>,
        patience: RetryPatience,
        jitter: f64,
    ) -> Result<Duration, ProviderError> {
        let error = failure.error;
        if !error.is_retryable() {
            return Err(error.clone());
        }
        let longest = match error.retry_after() {
            Some(_) => LONGEST_PAUSE_AT_A_NAMED_TIME,
            None => LONGEST_PAUSE,
        };
        let growing = growing_pause(self.failures).min(longest);
        let named = error.retry_after().or_else(|| usual_pause(error));
        let wait = growing.max(named.unwrap_or_default());
        if self.broken_answers >= MOST_BROKEN_ANSWERS
            || !self.ends_in_time(wait, patience, failure.at)
        {
            return Err(naming_the_time(error, error.retry_after()));
        }
        Ok(match named {
            Some(named) if named >= growing => after_a_named_time(named, jitter),
            _ => growing.mul_f64(SMALLEST_SHARE_OF_A_PAUSE + SPREAD_OF_A_PAUSE * jitter),
        })
    }

    pub(super) fn wait_for_others(
        self,
        error: &ProviderError,
        remaining: Duration,
        patience: RetryPatience,
        jitter: f64,
        now: Instant,
    ) -> Result<(Self, Duration), ProviderError> {
        let state = Self {
            failing_since: self.failing_since.or(Some(now)),
            ..self
        };
        if state.ends_in_time(remaining, patience, now) {
            Ok((state, after_a_named_time(remaining, jitter)))
        } else {
            Err(naming_the_time(error, Some(remaining)))
        }
    }

    fn ends_in_time(&self, wait: Duration, patience: RetryPatience, now: Instant) -> bool {
        let failing_for = self
            .failing_since
            .map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
        failing_for.saturating_add(wait) <= longest_outage(patience)
    }
}

fn longest_outage(patience: RetryPatience) -> Duration {
    match patience {
        RetryPatience::Outage => LONGEST_OUTAGE,
        RetryPatience::Overflow => LONGEST_OUTAGE_AT_A_FULL_CONTEXT,
        RetryPatience::Brief => LONGEST_BRIEF_OUTAGE,
    }
}

fn usual_pause(error: &ProviderError) -> Option<Duration> {
    match error.kind {
        ProviderErrorKind::RateLimited if names_short_quota(&error.message) => {
            Some(PAUSE_AT_A_LIMIT_PER_MINUTE)
        }
        ProviderErrorKind::RateLimited => Some(PAUSE_AT_A_RATE_LIMIT),
        _ => None,
    }
}

fn after_a_named_time(named: Duration, jitter: f64) -> Duration {
    named.mul_f64(1.0 + SPREAD_AFTER_A_NAMED_TIME * jitter)
}

fn growing_pause(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    FIRST_PAUSE
        .saturating_mul(1 << doublings)
        .min(LONGEST_PAUSE)
}

fn naming_the_time(error: &ProviderError, wait: Option<Duration>) -> ProviderError {
    let Some(wait) = wait else {
        return error.clone();
    };
    ProviderError {
        message: t!(
            TRY_AGAIN_IN,
            detail = error.message.as_str(),
            time = hours_and_minutes(wait)
        )
        .to_string(),
        ..error.clone()
    }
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
