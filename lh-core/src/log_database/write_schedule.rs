use std::time::Duration;

use tokio::time::Instant;

const ORDINARY_INTERVAL: Duration = Duration::from_secs(60);
const ERROR_INTERVAL: Duration = Duration::from_secs(2);
const ERROR_GATHERING: Duration = Duration::from_millis(250);

pub(super) struct WriteSchedule {
    last_attempt: Option<Instant>,
    ordinary_from: Instant,
    error_waits_since: Option<Instant>,
    failed_attempts: u32,
}

impl WriteSchedule {
    pub(super) fn starting_at(now: Instant) -> Self {
        Self {
            last_attempt: None,
            ordinary_from: now + ORDINARY_INTERVAL,
            error_waits_since: None,
            failed_attempts: 0,
        }
    }

    pub(super) fn error_arrived(&mut self, now: Instant) {
        self.error_waits_since.get_or_insert(now);
    }

    pub(super) fn write_now(&mut self, now: Instant) {
        self.ordinary_from = now;
    }

    pub(super) fn next_write(&self) -> Instant {
        let Some(since) = self.error_waits_since else {
            return self.ordinary_from;
        };
        let gathered = since + ERROR_GATHERING;
        let for_errors = self.last_attempt.map_or(gathered, |last| {
            gathered.max(last + self.interval_between_error_writes())
        });
        for_errors.min(self.ordinary_from)
    }

    fn interval_between_error_writes(&self) -> Duration {
        ERROR_INTERVAL
            .saturating_mul(2u32.saturating_pow(self.failed_attempts))
            .min(ORDINARY_INTERVAL)
    }

    pub(super) fn succeeded(&mut self, now: Instant) {
        *self = Self {
            last_attempt: Some(now),
            ..Self::starting_at(now)
        };
    }

    pub(super) fn failed(&mut self, now: Instant, is_urgent: bool) {
        *self = Self {
            last_attempt: Some(now),
            error_waits_since: is_urgent.then_some(now),
            failed_attempts: self.failed_attempts.saturating_add(1),
            ..Self::starting_at(now)
        };
    }
}
