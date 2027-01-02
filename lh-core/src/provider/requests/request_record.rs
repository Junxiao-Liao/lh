use std::time::Duration;

use crate::diagnostics::{ErrorRecord, Operation, record_named_operation};

use crate::provider::{ProviderError, ProviderErrorKind};

pub(crate) struct ModelRequestRecord<'a> {
    pub purpose: &'static str,
    pub model: &'a str,
    pub session_id: &'a str,
    pub duration: Duration,
}

impl ModelRequestRecord<'_> {
    pub(crate) fn succeeded(&self) {
        self.record_duration(false);
    }

    pub(crate) fn failed(&self, error: &ProviderError) {
        if error.kind == ProviderErrorKind::Cancelled {
            return;
        }
        self.record_duration(true);
        let kind = format!("{:?}", error.kind).to_lowercase();
        self.error(&error.loggable_text())
            .with_detail("error_kind", kind)
            .with_known_detail("protocol", error.protocol.as_deref())
            .with_known_detail("thinking_level", error.thinking_level.as_deref())
            .send();
    }

    pub(crate) fn failed_without_kind(&self, message: &'static str) {
        self.record_duration(true);
        self.error(message).send();
    }

    fn error(&self, message: &str) -> ErrorRecord {
        ErrorRecord::new("model_request", self.purpose, message)
            .in_session(self.session_id)
            .with_detail("model", self.model)
    }

    fn record_duration(&self, failed: bool) {
        record_named_operation(
            Operation::ModelRequest,
            Some(self.model),
            Some(self.session_id),
            self.duration,
            failed,
        );
    }
}
