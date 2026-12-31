use std::sync::Arc;

use tokio::sync::mpsc::UnboundedSender;

use crate::{
    provider::Usage,
    session_events::{EventSink, RequestKind, SessionEvent},
};

pub(super) struct ChildEventSink {
    pub(super) parent: Arc<dyn EventSink>,
    pub(super) parent_waits: bool,
    pub(super) response_usages: Option<UnboundedSender<Usage>>,
}

impl EventSink for ChildEventSink {
    fn emit(&self, event: SessionEvent) {
        if let (Some(usages), Some(usage)) = (&self.response_usages, own_response_usage(&event)) {
            let _ = usages.send(usage);
        }
        let is_awaited_pause = self.parent_waits && matches!(event, SessionEvent::RequestPaused(_));
        if is_awaited_pause || concerns_the_parent(&event) {
            self.parent.emit(event);
        }
    }
}

fn own_response_usage(event: &SessionEvent) -> Option<Usage> {
    match event {
        SessionEvent::RequestCompleted {
            kind: RequestKind::Turn | RequestKind::Side | RequestKind::Summary,
            usage,
            ..
        } => *usage,
        _ => None,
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
