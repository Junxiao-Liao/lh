use std::sync::Arc;

use crate::{
    session::{
        SessionOwnership,
        entry_tree::text_payload,
        input_admission::{DurableInput, InputAdmission},
    },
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
        &mut self,
        text: &str,
        now: TimestampMs,
    ) -> Result<DurableInput, TurnLoopError> {
        admit_input(&mut self.input_admission, text, now).await
    }
}

pub(super) async fn admit_input(
    input_admission: &mut InputAdmission,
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
