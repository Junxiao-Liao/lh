use serde::{Deserialize, Serialize};

use crate::session_store::OutputFileId;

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
    pub tool_name: String,
    pub operation: String,
    pub execution_outcome: ExecutionOutcome,
    pub effect_outcome: EffectOutcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounded_output: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub omission: Option<Omission>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_file: Option<OutputFileReference>,
}
