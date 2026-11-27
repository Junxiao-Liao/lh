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

pub fn v2_idle_stop(update: &v2::schema::SessionUpdate) -> Option<Option<v2::schema::StopReason>> {
    match update {
        v2::schema::SessionUpdate::StateUpdate(v2::schema::StateUpdate::Idle(idle)) => {
            Some(idle.stop_reason.clone())
        }
        _ => None,
    }
}

pub fn v2_active_state(update: &v2::schema::SessionUpdate) -> bool {
    matches!(
        update,
        v2::schema::SessionUpdate::StateUpdate(state)
            if !matches!(state, v2::schema::StateUpdate::Idle(_))
    )
}
