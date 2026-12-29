use std::sync::Arc;

use super::session_event::SessionEvent;

pub trait EventSink: Send + Sync {
    fn emit(&self, event: SessionEvent);
}

pub struct NullEventSink;

impl EventSink for NullEventSink {
    fn emit(&self, _event: SessionEvent) {}
}

#[derive(Clone)]
pub struct ToolProgress {
    sink: Arc<dyn EventSink>,
    call_id: String,
    tool_name: String,
}

impl ToolProgress {
    pub fn new(sink: Arc<dyn EventSink>, call_id: String, tool_name: String) -> Self {
        Self {
            sink,
            call_id,
            tool_name,
        }
    }

    pub fn progress(&self, output_tail: &str) {
        self.sink.emit(SessionEvent::ToolProgress {
            call_id: self.call_id.clone(),
            tool_name: self.tool_name.clone(),
            output_tail: output_tail.to_owned(),
        });
    }
}
