use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use crate::provider::{ProviderError, ProviderErrorKind};

const OUTAGES_BEFORE_A_BREAK: u32 = 5;
const BREAK_AFTER_OUTAGES: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct HealthKey {
    pub provider: String,
    pub model: Option<String>,
}

#[derive(Clone, Debug)]
struct Break {
    began: Instant,
    ends: Instant,
    error: ProviderError,
}

#[derive(Clone, Debug, Default)]
struct ModelHealth {
    outages: u32,
    pause: Option<Break>,
}

impl ModelHealth {
    fn after_failure(self, error: &ProviderError, delay: Duration, now: Instant) -> Self {
        let outages = self.outages + u32::from(error.kind == ProviderErrorKind::Outage);
        let wait = match error.kind {
            ProviderErrorKind::RateLimited
            | ProviderErrorKind::Quota
            | ProviderErrorKind::Overloaded => Some(delay),
            ProviderErrorKind::Outage if outages >= OUTAGES_BEFORE_A_BREAK => {
                Some(delay.max(BREAK_AFTER_OUTAGES))
            }
            ProviderErrorKind::Outage => error.retry_after().map(|_| delay),
            _ => None,
        };
        let pause = wait
            .and_then(|wait| now.checked_add(wait))
            .map(|ends| Break {
                began: now,
                ends,
                error: error.clone(),
            });
        Self {
            outages,
            pause: match (self.pause, pause) {
                (Some(earlier), Some(later)) if earlier.ends > later.ends => Some(earlier),
                (earlier, later) => later.or(earlier),
            },
        }
    }

    fn after_success(self, sent_at: Instant) -> Self {
        Self {
            outages: 0,
            pause: self.pause.filter(|pause| pause.began > sent_at),
        }
    }

    fn admit(self, now: Instant) -> (Self, Option<(ProviderError, Duration)>) {
        let Some(pause) = self.pause else {
            return (self, None);
        };
        let remaining = pause.ends.saturating_duration_since(now);
        if !remaining.is_zero() {
            let refusal = Some((pause.error.clone(), remaining));
            return (
                Self {
                    pause: Some(pause),
                    ..self
                },
                refusal,
            );
        }
        let while_one_request_tries = (self.outages >= OUTAGES_BEFORE_A_BREAK).then(|| Break {
            began: pause.began,
            ends: now + BREAK_AFTER_OUTAGES,
            error: pause.error,
        });
        (
            Self {
                pause: while_one_request_tries,
                ..self
            },
            None,
        )
    }
}

#[derive(Clone, Default)]
pub(crate) struct ProviderHealth {
    models: Arc<Mutex<HashMap<HealthKey, ModelHealth>>>,
}

impl ProviderHealth {
    pub(crate) fn admit(&self, key: &HealthKey, now: Instant) -> Option<(ProviderError, Duration)> {
        self.change(key, |health| health.admit(now))
    }

    pub(crate) fn record_failure(
        &self,
        key: &HealthKey,
        error: &ProviderError,
        delay: Duration,
        now: Instant,
    ) {
        self.change(key, |health| (health.after_failure(error, delay, now), ()));
    }

    pub(crate) fn record_success(&self, key: &HealthKey, sent_at: Instant) {
        self.change(key, |health| (health.after_success(sent_at), ()));
    }

    pub(crate) fn forget(&self, key: &HealthKey) {
        self.change(key, |_| (ModelHealth::default(), ()));
    }

    fn change<T>(
        &self,
        key: &HealthKey,
        transition: impl FnOnce(ModelHealth) -> (ModelHealth, T),
    ) -> T {
        let mut models = self.models.lock().unwrap_or_else(PoisonError::into_inner);
        let (health, outcome) = transition(models.remove(key).unwrap_or_default());
        if health.outages > 0 || health.pause.is_some() {
            models.insert(key.clone(), health);
        }
        outcome
    }
}
