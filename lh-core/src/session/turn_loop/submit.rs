use std::sync::Arc;

use crate::{
    entry_tree::text_payload,
    input_admission::{DurableInput, InputAdmission},
    session::SessionOwnership,
    store::TimestampMs,
};

use super::error::TurnLoopError;

pub struct SubmitHandle {
    input_admission: InputAdmission,
    #[expect(dead_code)]
    ownership: Arc<SessionOwnership>,
}

impl SubmitHandle {
    pub(super) fn open(input_admission: InputAdmission, ownership: Arc<SessionOwnership>) -> Self {
        Self {
            input_admission,
            ownership,
        }
    }

    pub async fn submit(
        &self,
        text: &str,
        now: TimestampMs,
    ) -> Result<DurableInput, TurnLoopError> {
        admit_input(&self.input_admission, text, now).await
    }
}

pub(super) async fn admit_input(
    input_admission: &InputAdmission,
    text: &str,
    now: TimestampMs,
) -> Result<DurableInput, TurnLoopError> {
    if text.is_empty() {
        return Err(TurnLoopError::EmptyInput);
    }
    let payload = text_payload(text).map_err(TurnLoopError::EntryTree)?;
    input_admission
        .admit(&payload, now)
        .await
        .map_err(TurnLoopError::InputAdmission)
}

pub(super) async fn admit_input_if_active(
    input_admission: &InputAdmission,
    text: &str,
    now: TimestampMs,
) -> Result<Option<DurableInput>, TurnLoopError> {
    if text.is_empty() {
        return Err(TurnLoopError::EmptyInput);
    }
    let payload = text_payload(text).map_err(TurnLoopError::EntryTree)?;
    input_admission
        .admit_if_active(&payload, now)
        .await
        .map_err(TurnLoopError::InputAdmission)
}
