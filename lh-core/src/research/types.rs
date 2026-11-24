use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as DeError};

pub use crate::session_events::{
    ResearchDepth, ResearchRunId, ResearchRunState, ResearchSummary, StopReason,
};
use crate::store::{SessionId, TimestampMs};

use super::citation_types::VerificationReport;
use super::error::ResearchError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DepthProfile {
    pub depth: ResearchDepth,
    pub token_budget: u64,
    pub reserve_percent: u8,
    pub max_rounds: u32,
    pub max_parallel_scouts: usize,
    pub max_fetches_per_round: usize,
    pub max_tool_calls: u32,
    pub max_no_progress: u32,
    pub max_failed_attempts: u32,
    pub output_shape: &'static str,
}

impl DepthProfile {
    pub fn for_depth(depth: ResearchDepth) -> Self {
        match depth {
            ResearchDepth::Quick => Self {
                depth,
                token_budget: 24_000,
                reserve_percent: 20,
                max_rounds: 2,
                max_parallel_scouts: 2,
                max_fetches_per_round: 4,
                max_tool_calls: 12,
                max_no_progress: 2,
                max_failed_attempts: 2,
                output_shape: "concise cited answer",
            },
            ResearchDepth::Standard => Self {
                depth,
                token_budget: 64_000,
                reserve_percent: 15,
                max_rounds: 4,
                max_parallel_scouts: 3,
                max_fetches_per_round: 8,
                max_tool_calls: 36,
                max_no_progress: 2,
                max_failed_attempts: 3,
                output_shape: "structured cited answer",
            },
            ResearchDepth::Deep => Self {
                depth,
                token_budget: 140_000,
                reserve_percent: 15,
                max_rounds: 7,
                max_parallel_scouts: 4,
                max_fetches_per_round: 12,
                max_tool_calls: 80,
                max_no_progress: 3,
                max_failed_attempts: 3,
                output_shape: "multi-section cited report",
            },
            ResearchDepth::VeryDeep => Self {
                depth,
                token_budget: 300_000,
                reserve_percent: 15,
                max_rounds: 12,
                max_parallel_scouts: 5,
                max_fetches_per_round: 20,
                max_tool_calls: 160,
                max_no_progress: 3,
                max_failed_attempts: 4,
                output_shape: "exhaustive multi-section cited report with cross-check",
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PassageId(String);

impl PassageId {
    pub fn new(value: impl Into<String>) -> Result<Self, ResearchError> {
        let value = value.into();
        let valid = value
            .strip_prefix("p-")
            .is_some_and(|hex| {
                (8..=32).contains(&hex.len())
                    && hex
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            });
        if !valid {
            return Err(ResearchError::InvalidPassageId { value });
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Serialize for PassageId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for PassageId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(DeError::custom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GapStatus {
    Open,
    Answered,
    Unanswerable,
}

impl GapStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Answered => "answered",
            Self::Unanswerable => "unanswerable",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "open" => Some(Self::Open),
            "answered" => Some(Self::Answered),
            "unanswerable" => Some(Self::Unanswerable),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GapRecord {
    pub gap_id: String,
    pub description: String,
    pub priority: u32,
    pub status: GapStatus,
    pub evidence_summary: Option<String>,
    pub created_round: u32,
    pub updated_round: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    WebFetch,
    WebSnippet,
    WorkspaceRead,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WebFetch => "web_fetch",
            Self::WebSnippet => "web_snippet",
            Self::WorkspaceRead => "workspace_read",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "web_fetch" => Some(Self::WebFetch),
            "web_snippet" => Some(Self::WebSnippet),
            "workspace_read" => Some(Self::WorkspaceRead),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceStatus {
    Fetched,
    Failed,
}

impl SourceStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fetched => "fetched",
            Self::Failed => "failed",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "fetched" => Some(Self::Fetched),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceRecord {
    pub canonical_locator: String,
    pub raw_locator: String,
    pub source_kind: SourceKind,
    pub tool_name: String,
    pub title: Option<String>,
    pub status: SourceStatus,
    pub http_status: Option<u16>,
    pub revision: Option<String>,
    pub error_detail: Option<String>,
    pub fetched_at: TimestampMs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassageRecord {
    pub passage_id: PassageId,
    pub canonical_locator: String,
    pub source_kind: SourceKind,
    pub title: Option<String>,
    pub excerpt_span: String,
    pub byte_len: u64,
    pub file_rel_path: String,
    pub created_at: TimestampMs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetainedPassage {
    pub record: PassageRecord,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Completed,
    Failed,
}

impl StepState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepRecord {
    pub step_key: String,
    pub phase: String,
    pub round_index: u32,
    pub state: StepState,
    pub tokens_spent: u64,
    pub tokens_estimated: bool,
    pub tool_calls: u32,
    pub result_payload: Option<String>,
    pub created_at: TimestampMs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResearchRunRecord {
    pub run_id: ResearchRunId,
    pub question: String,
    pub depth: ResearchDepth,
    pub parent_session_id: Option<SessionId>,
    pub context_brief: Option<String>,
    pub parallel: bool,
    pub token_budget: u64,
    pub reserve_percent: u8,
    pub max_rounds: u32,
    pub max_parallel_scouts: usize,
    pub max_fetches_per_round: usize,
    pub max_tool_calls: u32,
    pub max_no_progress: u32,
    pub max_failed_attempts: u32,
    pub state: ResearchRunState,
    pub stop_reason: Option<StopReason>,
    pub current_round: u32,
    pub consecutive_no_progress: u32,
    pub consecutive_failures: u32,
    pub outline: Vec<String>,
    pub report_markdown: Option<String>,
    pub report_json: Option<String>,
    pub created_at: TimestampMs,
    pub updated_at: TimestampMs,
    pub ended_at: Option<TimestampMs>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResearchListing {
    pub run_id: ResearchRunId,
    pub question: String,
    pub depth: ResearchDepth,
    pub state: ResearchRunState,
    pub stop_reason: Option<StopReason>,
    pub updated_at: TimestampMs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResearchLaunch {
    pub resume: Option<ResearchRunId>,
    pub question: Option<String>,
    pub depth: Option<ResearchDepth>,
    pub context_brief: Option<String>,
    pub parent_session_id: Option<SessionId>,
    pub parallel: Option<bool>,
    pub token_budget: Option<u64>,
    pub search_tools: Option<Vec<String>>,
    pub fetch_tools: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResearchOutcome {
    pub run_id: ResearchRunId,
    pub depth: ResearchDepth,
    pub state: ResearchRunState,
    pub stop_reason: StopReason,
    pub tokens_spent: u64,
    pub token_budget: u64,
    pub tool_calls: u32,
    pub passages_retained: usize,
    pub report_markdown: String,
    pub verification: VerificationReport,
}
