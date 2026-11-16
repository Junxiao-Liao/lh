//! The event sink over a channel: non-blocking, so a slow frontend drops live
//! events rather than stalling a turn. The durable record is unaffected.

use lh_core::{EventSink, SessionEvent};
use tokio::sync::mpsc;

use crate::app::state::EngineMessage;

pub struct ChannelEventSink {
    session: String,
    sender: mpsc::UnboundedSender<EngineMessage>,
}

impl ChannelEventSink {
    pub fn new(session: &str, sender: mpsc::UnboundedSender<EngineMessage>) -> Self {
        Self {
            session: session.to_owned(),
            sender,
        }
    }
}

impl EventSink for ChannelEventSink {
    fn emit(&self, event: SessionEvent) {
        let _ = self.sender.send(EngineMessage::Session {
            session: self.session.clone(),
            event,
        });
    }
}