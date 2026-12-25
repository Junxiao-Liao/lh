use std::sync::Arc;

use crate::session_events::{EventSink, RequestKind, SessionEvent};

pub(super) struct ChildEventSink {
    parent: Arc<dyn EventSink>,
}

impl ChildEventSink {
    pub(super) fn new(parent: Arc<dyn EventSink>) -> Self {
        Self { parent }
    }
}

impl EventSink for ChildEventSink {
    fn emit(&self, event: SessionEvent) {
        if concerns_the_parent(&event) {
            self.parent.emit(event);
        }
    }
}

fn concerns_the_parent(event: &SessionEvent) -> bool {
    matches!(
        event,
        SessionEvent::Diagnostic { .. }
            | SessionEvent::RequestCompleted {
                kind: RequestKind::Child,
                ..
            }
    )
}
