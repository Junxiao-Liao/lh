use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};

use super::store::DynamicWorkflowChildRecord;

pub(super) enum ReplayDecision {
    Stored { report: String },
    Rerun,
}

pub(super) fn decide(
    replay: &[DynamicWorkflowChildRecord],
    cursor: i64,
    digest: &str,
) -> ReplayDecision {
    match replay.get(cursor as usize) {
        Some(record) if record.prompt_digest == digest => match &record.report {
            Some(report) => ReplayDecision::Stored {
                report: report.clone(),
            },
            None => ReplayDecision::Rerun,
        },
        _ => ReplayDecision::Rerun,
    }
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
