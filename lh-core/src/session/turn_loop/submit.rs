use std::sync::Arc;

use crate::{
    dynamic_workflows::{UltracodeKeywordKey, ultracode_words},
    entry_tree::{UserMessage, user_message_payload},
    input_admission::{DurableInput, InputAdmission},
    session::SessionOwnership,
    store::TimestampMs,
};

use super::{error::TurnLoopError, runner::SessionRunner};

pub struct SubmitHandle {
    input_admission: InputAdmission,
    _ownership: Arc<SessionOwnership>,
}

impl SubmitHandle {
    pub(super) fn open(input_admission: InputAdmission, ownership: Arc<SessionOwnership>) -> Self {
        Self {
            input_admission,
            _ownership: ownership,
        }
    }

    pub async fn submit(
        &self,
        message: impl Into<UserMessage>,
        now: TimestampMs,
    ) -> Result<DurableInput, TurnLoopError> {
        admit_input(&self.input_admission, message, now).await
    }
}

impl SessionRunner {
    pub fn message_typed_by_user(&self, text: &str) -> UserMessage {
        UserMessage {
            text: text.to_owned(),
            ultracode: self.engine.children.is_some()
                && UltracodeKeywordKey::resolve(&self.engine.configuration.get())
                && !ultracode_words(text).is_empty(),
        }
    }
}

fn payload_of(message: &UserMessage) -> Result<String, TurnLoopError> {
    if message.text.is_empty() {
        return Err(TurnLoopError::EmptyInput);
    }
    user_message_payload(message).map_err(TurnLoopError::EntryTree)
}

pub(super) async fn admit_input(
    input_admission: &InputAdmission,
    message: impl Into<UserMessage>,
    now: TimestampMs,
) -> Result<DurableInput, TurnLoopError> {
    let payload = payload_of(&message.into())?;
    input_admission
        .admit(&payload, now)
        .await
        .map_err(TurnLoopError::InputAdmission)
}

pub(super) async fn admit_input_if_active(
    input_admission: &InputAdmission,
    message: impl Into<UserMessage>,
    now: TimestampMs,
) -> Result<Option<DurableInput>, TurnLoopError> {
    let payload = payload_of(&message.into())?;
    input_admission
        .admit_if_active(&payload, now)
        .await
        .map_err(TurnLoopError::InputAdmission)
}
