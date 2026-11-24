//! Pure replay decisions: resume walks the stored child starts in order, a
//! matching digest returns the stored report, and the first mismatch re-runs
//! that child and every child after it.

use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};

use super::store::WorkflowChildRecord;

pub enum ReplayDecision {
    Stored { report: String },
    Rerun,
}

pub fn decide(replay: &[WorkflowChildRecord], cursor: i64, digest: &str) -> ReplayDecision {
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

/// The digest covers everything that fixes the child's request: backend,
/// agent, prompt, resolved model (or harness command) and output schema.
/// Labels and phase headings are presentation and do not invalidate a stored
/// child.
pub fn prompt_digest(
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::{store::{SessionId, TimestampMs}, workflows::store::WorkflowChildRecord};

    fn record(order: i64, digest: &str, report: Option<&str>) -> WorkflowChildRecord {
        WorkflowChildRecord {
            run_id: crate::session_events::WorkflowRunId::new("wf-1").unwrap(),
            start_order: order,
            prompt_digest: digest.to_owned(),
            child_session_id: SessionId::new("c-1").unwrap(),
            agent: "explore".to_owned(),
            label: "task".to_owned(),
            report: report.map(str::to_owned),
            created_at: TimestampMs(1),
        }
    }

    #[test]
    fn a_matching_stored_report_replays_and_a_mismatch_reruns() {
        let digest = prompt_digest("lh", "explore", "task", "p/m", None);
        let replay = vec![record(0, &digest, Some("stored"))];
        assert!(matches!(decide(&replay, 0, &digest), ReplayDecision::Stored { report } if report == "stored"));
        assert!(matches!(decide(&replay, 0, "other"), ReplayDecision::Rerun));
        assert!(matches!(decide(&replay, 1, &digest), ReplayDecision::Rerun));
    }

    #[test]
    fn a_lost_report_reruns_and_the_digest_covers_the_backend_and_schema() {
        let digest = prompt_digest("lh", "explore", "task", "p/m", None);
        let replay = vec![record(0, &digest, None)];
        assert!(matches!(decide(&replay, 0, &digest), ReplayDecision::Rerun));
        let with_schema = prompt_digest("lh", "explore", "task", "p/m", Some(&json!({"type":"object"})));
        assert_ne!(digest, with_schema);
        let other_backend = prompt_digest("codex", "explore", "task", "p/m", None);
        assert_ne!(digest, other_backend);
    }
}