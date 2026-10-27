use std::sync::Arc;

use crate::{
    session_store::{DurableInput, SessionId, SessionStore, TimestampMs},
    writer_lock::OwnerGuard,
};

use super::{error::RunnerError, text_payload::text_payload};

pub struct SubmitHandle {
    store: SessionStore,
    #[expect(dead_code)]
    ownership: Arc<OwnerGuard>,
}

impl SubmitHandle {
    pub(super) fn open(
        sessions_directory: &std::path::Path,
        id: &SessionId,
        ownership: Arc<OwnerGuard>,
        now: TimestampMs,
    ) -> Result<Self, RunnerError> {
        let store = SessionStore::open(sessions_directory, id, now)?;
        Ok(Self { store, ownership })
    }

    pub fn submit(&mut self, text: &str, now: TimestampMs) -> Result<DurableInput, RunnerError> {
        admit_input(&mut self.store, text, now)
    }
}

pub(super) fn admit_input(
    store: &mut SessionStore,
    text: &str,
    now: TimestampMs,
) -> Result<DurableInput, RunnerError> {
    if text.is_empty() {
        return Err(RunnerError::EmptyInput);
    }
    let payload = text_payload(text)?;
    store.admit_input(&payload, now).map_err(RunnerError::from)
}
