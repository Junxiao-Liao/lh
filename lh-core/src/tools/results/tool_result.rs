use serde::{Deserialize, Serialize};

use super::Termination;
use super::child_report::ChildReport;
use super::file_results::{FileWrite, ImageRecord, ServedFile};
use super::output_files::OutputFileId;
use super::task_report::TaskReport;
use crate::project_state::ProjectStatePaths;
use crate::session_events::ToolOutcome;
use crate::tools::approval::ExecutionLocation;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExecutionOutcome {
    Completed,
    Running,
    Rejected,
    Failed,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EffectOutcome {
    None,
    Committed,
    Partial,
    Possible,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReachedLimit {
    Lines,
    Bytes,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Omission {
    pub reached_limit: ReachedLimit,
    pub omitted_lines: u64,
    pub omitted_bytes: u64,
    pub first_line_partial: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputFileReference {
    pub output_file_id: OutputFileId,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolResult {
    pub call_id: String,
    pub tool_name: String,
    pub operation: String,
    pub execution_outcome: ExecutionOutcome,
    pub effect_outcome: EffectOutcome,
    #[serde(default, skip_serializing_if = "ExecutionLocation::is_host")]
    pub execution_location: ExecutionLocation,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub termination: Option<Termination>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounded_output: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub omission: Option<Omission>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_file: Option<OutputFileReference>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub output_unavailable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub served: Option<ServedFile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<FileWrite>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edit_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<TaskReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub child: Option<ChildReport>,
}

impl OutputFileReference {
    pub(crate) fn resolved_in(self, project: &ProjectStatePaths) -> Self {
        Self {
            path: project
                .resolve_recorded_path(&self.path)
                .to_string_lossy()
                .into_owned(),
            ..self
        }
    }
}

impl ToolResult {
    pub fn outcome(&self) -> ToolOutcome {
        match (self.termination, self.exit_code) {
            (Some(Termination::Interrupted), _) => ToolOutcome::Interrupted,
            (Some(Termination::TimedOut { seconds }), _) => ToolOutcome::TimedOut { seconds },
            (Some(Termination::Signaled { signal }), _) => ToolOutcome::Signaled { signal },
            (None, Some(code)) => ToolOutcome::Exited { code },
            (None, None) => match self.execution_outcome {
                ExecutionOutcome::Completed => ToolOutcome::Completed,
                ExecutionOutcome::Running => ToolOutcome::Running,
                ExecutionOutcome::Failed => ToolOutcome::Failed,
                ExecutionOutcome::Rejected => ToolOutcome::Rejected,
                ExecutionOutcome::Unknown => ToolOutcome::Unknown,
            },
        }
    }

    pub(crate) fn with_output_file_resolved_in(self, project: &ProjectStatePaths) -> Self {
        Self {
            output_file: self.output_file.map(|file| file.resolved_in(project)),
            ..self
        }
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}
