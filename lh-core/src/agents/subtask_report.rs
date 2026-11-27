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
