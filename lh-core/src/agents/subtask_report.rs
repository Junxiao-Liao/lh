//! The subtask report entry payload: a user-initiated delegation's result as
//! parent history. It renders into the next request as a user-role message
//! carrying the task and the report; the child transcript never crosses.

use serde::{Deserialize, Serialize};

use crate::{
    provider::Usage,
    session_events::TaskState,
    store::SessionId,
    tools::OutputFileReference,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubtaskReport {
    pub child_id: SessionId,
    pub agent: String,
    pub label: String,
    pub task: String,
    pub status: TaskState,
    pub report: String,
    pub usage: Option<Usage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_file: Option<OutputFileReference>,
}

pub fn subtask_report_payload(report: &SubtaskReport) -> Result<String, serde_json::Error> {
    serde_json::to_string(report)
}

pub fn payload_subtask_report(payload: &str) -> Result<SubtaskReport, serde_json::Error> {
    serde_json::from_str(payload)
}

/// The user-role message a recorded subtask report renders into: the task and
/// the bounded report, never the child transcript.
pub fn render_subtask_report(report: &SubtaskReport) -> String {
    let mut text = format!(
        "Subtask {} ({}) - {}\nTask: {}\nReport: {}",
        report.agent,
        report.label,
        report.status.as_str(),
        report.task,
        report.report
    );
    if let Some(output_file) = &report.output_file {
        text.push_str(&format!("\nFull report: {}", output_file.path));
    }
    text
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn a_report_round_trips() {
        let report = SubtaskReport {
            child_id: SessionId::new("child-1").unwrap(),
            agent: "explore".into(),
            label: "repo survey".into(),
            task: "survey the repo".into(),
            status: TaskState::Completed,
            report: "findings".into(),
            usage: Some(Usage {
                uncached_input: 10,
                cache_read: 0,
                cache_write: 0,
                output: 5,
                reasoning: None,
            }),
            output_file: None,
        };
        let payload = subtask_report_payload(&report).unwrap();
        assert_eq!(payload_subtask_report(&payload).unwrap(), report);
    }

    #[test]
    fn a_corrupt_payload_fails() {
        assert!(payload_subtask_report("{\"agent\":\"explore\"}").is_err());
        assert!(payload_subtask_report("not json").is_err());
    }
}