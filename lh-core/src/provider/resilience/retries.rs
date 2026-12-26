use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

use super::{
    health::{HealthKey, ProviderHealth},
    policy::{Failure, RetryState},
};
use crate::provider::{ProviderError, RequestPause, RetryPatience};

type OnPause<'a> = &'a (dyn Fn(RequestPause) + Send + Sync);

pub(crate) struct Retries<'a> {
    patience: RetryPatience,
    state: RetryState,
    shared: Option<(&'a ProviderHealth, HealthKey)>,
    on_pause: OnPause<'a>,
    cancel: &'a CancellationToken,
}

impl<'a> Retries<'a> {
    pub(crate) fn new(
        patience: RetryPatience,
        on_pause: OnPause<'a>,
        cancel: &'a CancellationToken,
    ) -> Self {
        Self {
            patience,
            state: RetryState::default(),
            shared: None,
            on_pause,
            cancel,
        }
    }

    pub(crate) fn sharing(mut self, health: &'a ProviderHealth, key: HealthKey) -> Self {
        self.shared = Some((health, key));
        self
    }

    pub(crate) async fn wait_for_others(&mut self) -> Result<(), ProviderError> {
        while let Some((error, remaining)) = self
            .shared
            .as_ref()
            .and_then(|(health, key)| health.admit(key, Instant::now()))
        {
            let (state, delay) = self.state.wait_for_others(
                &error,
                remaining,
                self.patience,
                rand::random(),
                Instant::now(),
            )?;
            self.state = state;
            self.pause(&error, delay).await?;
        }
        Ok(())
    }

    pub(crate) async fn pause_after(
        &mut self,
        error: &ProviderError,
        answer_started: bool,
    ) -> Result<(), ProviderError> {
        let failure = Failure {
            error,
            answer_started,
            at: Instant::now(),
        };
        self.state = self.state.after(&failure);
        let delay = self
            .state
            .next_pause(&failure, self.patience, rand::random())?;
        if let Some((health, key)) = &self.shared {
            health.record_failure(key, error, delay, failure.at);
        }
        self.pause(error, delay).await
    }

    pub(crate) fn succeeded(&self, sent_at: Instant) {
        if let Some((health, key)) = &self.shared {
            health.record_success(key, sent_at);
        }
    }

    async fn pause(&self, error: &ProviderError, delay: Duration) -> Result<(), ProviderError> {
        (self.on_pause)(RequestPause {
            reason: error.message.clone(),
            delay,
        });
        tokio::select! {
            biased;
            _ = self.cancel.cancelled() => {
                if let Some((health, key)) = &self.shared {
                    health.forget(key);
                }
                Err(ProviderError::cancelled(error.provider.as_deref().unwrap_or_default()))
            }
            _ = tokio::time::sleep(delay) => Ok(()),
        }
    }
}
