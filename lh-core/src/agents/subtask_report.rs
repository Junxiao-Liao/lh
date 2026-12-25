use serde::{Deserialize, Serialize};

use super::resume_hint;
use crate::{
    project_state::ProjectStatePaths,
    prompts::{prompt_text, render_template},
    provider::Usage,
    session_events::TaskState,
    store::SessionId,
    tools::OutputFileReference,
};

const REPORT_TEMPLATE: &str = include_str!("../../prompts/sections/subtask_report.md");
const OUTPUT_FILE_TEMPLATE: &str =
    include_str!("../../prompts/sections/subtask_report_output_file.md");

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

impl SubtaskReport {
    pub fn with_output_file_resolved_in(self, project: &ProjectStatePaths) -> Self {
        Self {
            output_file: self.output_file.map(|file| file.resolved_in(project)),
            ..self
        }
    }
}

pub(crate) fn subtask_report_payload(report: &SubtaskReport) -> Result<String, serde_json::Error> {
    serde_json::to_string(report)
}

pub fn payload_subtask_report(payload: &str) -> Result<SubtaskReport, serde_json::Error> {
    serde_json::from_str(payload)
}

pub(crate) fn subtask_report_for_model(report: &SubtaskReport) -> String {
    let rendered = render_subtask_report(report);
    if matches!(report.status, TaskState::Failed | TaskState::Interrupted) {
        format!("{rendered}\n{}", resume_hint(report.child_id.as_str()))
    } else {
        rendered
    }
}

pub fn render_subtask_report(report: &SubtaskReport) -> String {
    let mut text = render_template(
        prompt_text(REPORT_TEMPLATE),
        &[
            ("agent", report.agent.as_str()),
            ("label", report.label.as_str()),
            ("status", report.status.as_str()),
            ("task", report.task.as_str()),
            ("report", report.report.as_str()),
        ],
    );
    if let Some(output_file) = &report.output_file {
        text.push('\n');
        text.push_str(&render_template(
            prompt_text(OUTPUT_FILE_TEMPLATE),
            &[("path", output_file.path.as_str())],
        ));
    }
    text
}
