use std::sync::Arc;

use tokio::sync::mpsc::UnboundedSender;

use crate::{
    agents::ChildSpawnRequest,
    provider::Usage,
    session_events::{EventSink, RequestKind, SessionEvent},
};

pub(super) struct ChildEventSink {
    parent: Arc<dyn EventSink>,
    parent_waits: bool,
    response_usages: Option<UnboundedSender<Usage>>,
}

impl ChildEventSink {
    pub(super) fn new(parent: &Arc<dyn EventSink>, request: &ChildSpawnRequest) -> Self {
        Self {
            parent: Arc::clone(parent),
            parent_waits: !request.background,
            response_usages: request.response_usages.clone(),
        }
    }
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
