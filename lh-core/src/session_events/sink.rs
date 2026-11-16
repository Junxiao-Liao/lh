use std::sync::Arc;

use super::session_event::SessionEvent;

/// The frontend's live event channel, installed at assembly. `emit` must not
/// block: the engine calls it from the turn loop and tools call it from their
/// execution threads, so a slow or absent frontend drops events rather than
/// stalling a turn. The durable record is unaffected.
pub trait EventSink: Send + Sync {
    fn emit(&self, event: SessionEvent);
}

/// A sink that discards events, for engine runs with no frontend attached.
pub struct NullEventSink;

impl EventSink for NullEventSink {
    fn emit(&self, _event: SessionEvent) {}
}

/// The narrow event view a tool receives: it can report progress for its own
/// call and nothing else. The turn loop constructs it per call from the
/// installed sink, so a tool cannot emit session-level events. It is owned and
/// cloneable so a tool can move it onto its execution thread.
#[derive(Clone)]
pub struct ToolProgress {
    sink: Arc<dyn EventSink>,
    call_id: String,
}

impl ToolProgress {
    pub fn new(sink: Arc<dyn EventSink>, call_id: String) -> Self {
        Self { sink, call_id }
    }

    pub fn progress(&self, output_tail: &str) {
        self.sink.emit(SessionEvent::ToolProgress {
            call_id: self.call_id.clone(),
            output_tail: output_tail.to_owned(),
        });
    }
}