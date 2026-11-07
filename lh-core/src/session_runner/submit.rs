use std::sync::Arc;

use crate::session_store::{DurableInput, SessionId, SessionStore, TimestampMs};

use super::{error::RunnerError, ownership::SessionOwnership, text_payload::text_payload};

pub struct SubmitHandle {
    store: SessionStore,
    #[expect(dead_code)]
    ownership: Arc<SessionOwnership>,
}

impl SubmitHandle {
    pub(super) async fn open(
        sessions_directory: &std::path::Path,
        id: &SessionId,
        ownership: Arc<SessionOwnership>,
        now: TimestampMs,
    ) -> Result<Self, RunnerError> {
        let store = SessionStore::open(sessions_directory, id, now).await?;
        Ok(Self { store, ownership })
    }

    pub async fn submit(
        &mut self,
        text: &str,
        now: TimestampMs,
    ) -> Result<DurableInput, RunnerError> {
        admit_input(&mut self.store, text, now).await
    }
}

pub(super) async fn admit_input(
    store: &mut SessionStore,
    text: &str,
    now: TimestampMs,
) -> Result<DurableInput, RunnerError> {
    if text.is_empty() {
        return Err(RunnerError::EmptyInput);
    }
    let payload = text_payload(text)?;
    store
        .admit_input(&payload, now)
        .await
        .map_err(RunnerError::from)
}
