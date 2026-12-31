use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};

use crate::session_events::DynamicWorkflowAgentState;

use super::storage::DynamicWorkflowAgentRecord;

pub(super) fn take_stored_agent(
    earlier: &mut Vec<DynamicWorkflowAgentRecord>,
    call_position: &str,
    digest: &str,
) -> Option<DynamicWorkflowAgentRecord> {
    let index = earlier
        .iter()
        .rposition(|record| record.call_position.as_deref() == Some(call_position))
        .or_else(|| {
            earlier
                .iter()
                .position(|record| record.call_position.is_none() && record.prompt_digest == digest)
        })?;
    let record = earlier.remove(index);
    (record.prompt_digest == digest && record.state == DynamicWorkflowAgentState::Completed)
        .then_some(record)
}

pub(super) fn prompt_digest(
    backend: &str,
    agent: &str,
    prompt: &str,
    model: &str,
    schema: Option<&Json>,
) -> String {
    let canonical = json!({
        "backend": backend,
        "agent": agent,
        "prompt": prompt,
        "model": model,
        "schema": schema.cloned().unwrap_or(Json::Null),
    });
    let bytes = serde_json::to_vec(&canonical).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}
