use serde_json::Value;

use super::{
    record_queue::{QueuedRecord, send_record},
    secret_scrubbing::bound_diagnostic,
};

const MAX_MESSAGE_CHARS: usize = 512;
const MAX_DETAIL_CHARS: usize = 128;
const MAX_UNSCRUBBED_CHARS: usize = 8 * 1024;

#[derive(Debug)]
pub(crate) struct ErrorRecord {
    pub component: &'static str,
    pub event: &'static str,
    pub message: String,
    pub session_id: Option<String>,
    pub details: Vec<(&'static str, String)>,
    pub occurred_at_ms: i64,
}

impl ErrorRecord {
    pub(crate) fn new(component: &'static str, event: &'static str, message: &str) -> Self {
        Self {
            component,
            event,
            message: message.chars().take(MAX_UNSCRUBBED_CHARS).collect(),
            session_id: None,
            details: Vec::new(),
            occurred_at_ms: chrono::Utc::now().timestamp_millis(),
        }
    }

    pub(crate) fn in_session(mut self, session_id: &str) -> Self {
        self.session_id = Some(session_id.to_owned());
        self
    }

    pub(crate) fn with_detail(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.details.push((name, value.into()));
        self
    }

    pub(crate) fn with_known_detail(self, name: &'static str, value: Option<&str>) -> Self {
        match value {
            Some(value) => self.with_detail(name, value),
            None => self,
        }
    }

    pub(crate) fn send(self) {
        send_record(QueuedRecord::Error(self));
    }

    pub(crate) fn scrubbed(self) -> Self {
        Self {
            message: bound_diagnostic(&self.message, MAX_MESSAGE_CHARS),
            details: self
                .details
                .into_iter()
                .map(|(name, value)| (name, bound_diagnostic(&value, MAX_DETAIL_CHARS)))
                .collect(),
            ..self
        }
    }

    pub(crate) fn details_json(&self) -> Option<String> {
        let details: serde_json::Map<String, Value> = self
            .details
            .iter()
            .map(|(name, value)| ((*name).to_owned(), Value::String(value.clone())))
            .collect();
        (!details.is_empty()).then(|| Value::Object(details).to_string())
    }

    pub(crate) fn is_same_problem(&self, other: &Self) -> bool {
        self.component == other.component
            && self.event == other.event
            && self.session_id == other.session_id
            && self.message == other.message
    }
}
