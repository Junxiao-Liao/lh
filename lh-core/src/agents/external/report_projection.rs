//! Pure projection of harness updates into the child's final report text.
//! v1 chunks append; v2 chunks append per message id and whole-message
//! upserts patch, clear or preserve the accumulated content. Thought chunks,
//! tool output and replayed history never enter the report: the collector
//! only applies updates once the prompt is sent.

use std::collections::HashMap;

use agent_client_protocol::{v1, v2};

pub fn v1_chunk_text(update: &v1::schema::SessionUpdate) -> Option<String> {
    match update {
        v1::schema::SessionUpdate::AgentMessageChunk(chunk) => {
            Some(v1_content_text(&chunk.content))
        }
        _ => None,
    }
}

fn v1_content_text(content: &v1::schema::ContentBlock) -> String {
    match content {
        v1::schema::ContentBlock::Text(text) => text.text.clone(),
        v1::schema::ContentBlock::Image(image) => format!("[image: {}]", image.mime_type),
        v1::schema::ContentBlock::Audio(audio) => format!("[audio: {}]", audio.mime_type),
        v1::schema::ContentBlock::ResourceLink(link) => {
            format!("[resource: {}]", link.uri)
        }
        _ => "[unsupported content]".to_owned(),
    }
}

/// v2 agent-message text in first-seen message order, with snapshot patches.
#[derive(Default)]
pub struct V2TextProjection {
    order: Vec<v2::schema::MessageId>,
    messages: HashMap<v2::schema::MessageId, String>,
}

impl V2TextProjection {
    pub fn apply(&mut self, update: &v2::schema::SessionUpdate) {
        match update {
            v2::schema::SessionUpdate::AgentMessageChunk(chunk) => {
                let text = self.message_text(chunk.message_id.clone());
                text.push_str(&v2_content_text(&chunk.content));
            }
            v2::schema::SessionUpdate::AgentMessage(message) => {
                let text = self.message_text(message.message_id.clone());
                match &message.content {
                    agent_client_protocol::schema::MaybeUndefined::Undefined => {}
                    agent_client_protocol::schema::MaybeUndefined::Null => text.clear(),
                    agent_client_protocol::schema::MaybeUndefined::Value(blocks) => {
                        *text = blocks.iter().map(v2_content_text).collect();
                    }
                }
            }
            _ => {}
        }
    }

    fn message_text(&mut self, message_id: v2::schema::MessageId) -> &mut String {
        if !self.messages.contains_key(&message_id) {
            self.order.push(message_id.clone());
        }
        self.messages.entry(message_id).or_default()
    }

    pub fn text(&self) -> String {
        self.order
            .iter()
            .filter_map(|message_id| self.messages.get(message_id))
            .cloned()
            .collect()
    }
}

fn v2_content_text(content: &v2::schema::ContentBlock) -> String {
    match content {
        v2::schema::ContentBlock::Text(text) => text.text.clone(),
        v2::schema::ContentBlock::Image(image) => format!("[image: {}]", image.mime_type),
        v2::schema::ContentBlock::Audio(audio) => format!("[audio: {}]", audio.mime_type),
        v2::schema::ContentBlock::ResourceLink(link) => {
            format!("[resource: {}]", link.uri)
        }
        _ => "[unsupported content]".to_owned(),
    }
}

/// The idle stop reason when the update reports foreground work idle.
pub fn v2_idle_stop(update: &v2::schema::SessionUpdate) -> Option<Option<v2::schema::StopReason>> {
    match update {
        v2::schema::SessionUpdate::StateUpdate(v2::schema::StateUpdate::Idle(idle)) => {
            Some(idle.stop_reason.clone())
        }
        _ => None,
    }
}

/// Whether the update reports foreground work active (running, blocked on
/// action, or a state this client does not recognize).
pub fn v2_active_state(update: &v2::schema::SessionUpdate) -> bool {
    matches!(
        update,
        v2::schema::SessionUpdate::StateUpdate(state)
            if !matches!(state, v2::schema::StateUpdate::Idle(_))
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn v1_chunks_append_agent_text_only() {
        let chunk = v1::schema::SessionUpdate::AgentMessageChunk(v1::schema::ContentChunk::new(
            v1::schema::ContentBlock::Text(v1::schema::TextContent::new("hello")),
        ));
        assert_eq!(v1_chunk_text(&chunk).as_deref(), Some("hello"));
        let thought = v1::schema::SessionUpdate::AgentThoughtChunk(v1::schema::ContentChunk::new(
            v1::schema::ContentBlock::Text(v1::schema::TextContent::new("thinking")),
        ));
        assert_eq!(v1_chunk_text(&thought), None);
    }

    #[test]
    fn v2_snapshots_patch_accumulated_chunks() {
        let mut projection = V2TextProjection::default();
        let id = v2::schema::MessageId::new("m1");
        projection.apply(&v2::schema::SessionUpdate::AgentMessageChunk(
            v2::schema::ContentChunk::new("hello ".into(), id.clone()),
        ));
        projection.apply(&v2::schema::SessionUpdate::AgentMessageChunk(
            v2::schema::ContentChunk::new("world".into(), id.clone()),
        ));
        assert_eq!(projection.text(), "hello world");
        projection.apply(&v2::schema::SessionUpdate::AgentMessage(
            v2::schema::AgentMessage::new(id.clone()).content(vec!["replaced".into()]),
        ));
        assert_eq!(projection.text(), "replaced");
        projection.apply(&v2::schema::SessionUpdate::AgentMessage(
            v2::schema::AgentMessage::new(id).content(agent_client_protocol::schema::MaybeUndefined::Null),
        ));
        assert_eq!(projection.text(), "");
    }

    #[test]
    fn idle_and_active_states_are_distinguished() {
        let idle = v2::schema::SessionUpdate::StateUpdate(v2::schema::StateUpdate::Idle(
            v2::schema::IdleStateUpdate::new().stop_reason(v2::schema::StopReason::EndTurn),
        ));
        assert_eq!(v2_idle_stop(&idle), Some(Some(v2::schema::StopReason::EndTurn)));
        assert!(!v2_active_state(&idle));
        let running = v2::schema::SessionUpdate::StateUpdate(v2::schema::StateUpdate::Running(
            v2::schema::RunningStateUpdate::new(),
        ));
        assert_eq!(v2_idle_stop(&running), None);
        assert!(v2_active_state(&running));
    }
}