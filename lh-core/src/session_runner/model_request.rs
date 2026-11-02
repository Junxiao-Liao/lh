use crate::{
    provider::{ModelMessage, ModelRequest, Role},
    session_store::{EntryKind, EntryOrdinal, SessionStore},
    tools::{payload_tool_result, render_tool_result},
};

use super::{error::RunnerError, text_payload::entry_text};

pub fn model_request(
    store: &SessionStore,
    leaf: EntryOrdinal,
    start: EntryOrdinal,
) -> Result<ModelRequest, RunnerError> {
    let mut messages = Vec::new();
    let mut current = Some(leaf);
    while let Some(ordinal) = current {
        if ordinal < start {
            break;
        }
        let entry = store
            .entry(ordinal)?
            .ok_or(RunnerError::InvalidTranscript { ordinal })?;
        current = entry.parent;
        match entry.kind {
            EntryKind::UserMessage => messages.push(ModelMessage {
                role: Role::User,
                text: entry_text(&entry)?.to_owned(),
            }),
            EntryKind::AssistantMessage => messages.push(ModelMessage {
                role: Role::Assistant,
                text: entry_text(&entry)?.to_owned(),
            }),
            EntryKind::ToolResult => {
                let result = payload_tool_result(&entry.payload)
                    .map_err(|_| RunnerError::InvalidTranscript { ordinal })?;
                messages.push(ModelMessage {
                    role: Role::Tool,
                    text: render_tool_result(&result),
                });
            }
            _ => {}
        }
    }
    messages.reverse();
    Ok(ModelRequest { messages })
}
