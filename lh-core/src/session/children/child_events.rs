use std::sync::Arc;

use crate::session_events::{EventSink, RequestKind, SessionEvent};

pub(super) struct ChildEventSink {
    pub(super) parent: Arc<dyn EventSink>,
    pub(super) parent_waits: bool,
}

impl EventSink for ChildEventSink {
    fn emit(&self, event: SessionEvent) {
        let is_awaited_pause = self.parent_waits && matches!(event, SessionEvent::RequestPaused(_));
        if is_awaited_pause || concerns_the_parent(&event) {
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
