use toasty::Model;
use toasty::schema::Model as _;

use crate::{
    session_events::{DeepResearchDepth, DeepResearchRunState, StopReason},
    store::TimestampMs,
};

use super::{
    citation_types::CitationVerdictKind,
    types::{GapStatus, SourceKind, SourceStatus, StepState},
};

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum DeepResearchDepthRow {
    #[column(variant = "quick")]
    Quick,
    #[column(variant = "standard")]
    Standard,
    #[column(variant = "deep")]
    Deep,
    #[column(variant = "very_deep")]
    VeryDeep,
}

impl From<DeepResearchDepth> for DeepResearchDepthRow {
    fn from(depth: DeepResearchDepth) -> Self {
        match depth {
            DeepResearchDepth::Quick => Self::Quick,
            DeepResearchDepth::Standard => Self::Standard,
            DeepResearchDepth::Deep => Self::Deep,
            DeepResearchDepth::VeryDeep => Self::VeryDeep,
        }
    }
}

impl From<DeepResearchDepthRow> for DeepResearchDepth {
    fn from(row: DeepResearchDepthRow) -> Self {
        match row {
            DeepResearchDepthRow::Quick => Self::Quick,
            DeepResearchDepthRow::Standard => Self::Standard,
            DeepResearchDepthRow::Deep => Self::Deep,
            DeepResearchDepthRow::VeryDeep => Self::VeryDeep,
        }
    }
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum DeepResearchRunStateRow {
    #[column(variant = "running")]
    Running,
    #[column(variant = "completed")]
    Completed,
    #[column(variant = "interrupted")]
    Interrupted,
    #[column(variant = "failed")]
    Failed,
}

impl From<DeepResearchRunState> for DeepResearchRunStateRow {
    fn from(state: DeepResearchRunState) -> Self {
        match state {
            DeepResearchRunState::Running => Self::Running,
            DeepResearchRunState::Completed => Self::Completed,
            DeepResearchRunState::Interrupted => Self::Interrupted,
            DeepResearchRunState::Failed => Self::Failed,
        }
    }
}

impl From<DeepResearchRunStateRow> for DeepResearchRunState {
    fn from(row: DeepResearchRunStateRow) -> Self {
        match row {
            DeepResearchRunStateRow::Running => Self::Running,
            DeepResearchRunStateRow::Completed => Self::Completed,
            DeepResearchRunStateRow::Interrupted => Self::Interrupted,
            DeepResearchRunStateRow::Failed => Self::Failed,
        }
    }
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum StopReasonRow {
    #[column(variant = "answered_gaps")]
    AnsweredGaps,
    #[column(variant = "budget_exhausted")]
    BudgetExhausted,
    #[column(variant = "diminishing_returns")]
    DiminishingReturns,
    #[column(variant = "failed_attempts")]
    FailedAttempts,
    #[column(variant = "unanswerable")]
    Unanswerable,
    #[column(variant = "interrupted")]
    Interrupted,
}

impl From<StopReason> for StopReasonRow {
    fn from(reason: StopReason) -> Self {
        match reason {
            StopReason::AnsweredGaps => Self::AnsweredGaps,
            StopReason::BudgetExhausted => Self::BudgetExhausted,
            StopReason::DiminishingReturns => Self::DiminishingReturns,
            StopReason::FailedAttempts => Self::FailedAttempts,
            StopReason::Unanswerable => Self::Unanswerable,
            StopReason::Interrupted => Self::Interrupted,
        }
    }
}

impl From<StopReasonRow> for StopReason {
    fn from(row: StopReasonRow) -> Self {
        match row {
            StopReasonRow::AnsweredGaps => Self::AnsweredGaps,
            StopReasonRow::BudgetExhausted => Self::BudgetExhausted,
            StopReasonRow::DiminishingReturns => Self::DiminishingReturns,
            StopReasonRow::FailedAttempts => Self::FailedAttempts,
            StopReasonRow::Unanswerable => Self::Unanswerable,
            StopReasonRow::Interrupted => Self::Interrupted,
        }
    }
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum GapStatusRow {
    #[column(variant = "open")]
    Open,
    #[column(variant = "answered")]
    Answered,
    #[column(variant = "unanswerable")]
    Unanswerable,
}

impl From<GapStatus> for GapStatusRow {
    fn from(status: GapStatus) -> Self {
        match status {
            GapStatus::Open => Self::Open,
            GapStatus::Answered => Self::Answered,
            GapStatus::Unanswerable => Self::Unanswerable,
        }
    }
}

impl From<GapStatusRow> for GapStatus {
    fn from(row: GapStatusRow) -> Self {
        match row {
            GapStatusRow::Open => Self::Open,
            GapStatusRow::Answered => Self::Answered,
            GapStatusRow::Unanswerable => Self::Unanswerable,
        }
    }
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum SourceKindRow {
    #[column(variant = "web_fetch")]
    WebFetch,
    #[column(variant = "web_snippet")]
    WebSnippet,
    #[column(variant = "workspace_read")]
    WorkspaceRead,
}

impl From<SourceKind> for SourceKindRow {
    fn from(kind: SourceKind) -> Self {
        match kind {
            SourceKind::WebFetch => Self::WebFetch,
            SourceKind::WebSnippet => Self::WebSnippet,
            SourceKind::WorkspaceRead => Self::WorkspaceRead,
        }
    }
}

impl From<SourceKindRow> for SourceKind {
    fn from(row: SourceKindRow) -> Self {
        match row {
            SourceKindRow::WebFetch => Self::WebFetch,
            SourceKindRow::WebSnippet => Self::WebSnippet,
            SourceKindRow::WorkspaceRead => Self::WorkspaceRead,
        }
    }
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum SourceStatusRow {
    #[column(variant = "fetched")]
    Fetched,
    #[column(variant = "failed")]
    Failed,
}

impl From<SourceStatus> for SourceStatusRow {
    fn from(status: SourceStatus) -> Self {
        match status {
            SourceStatus::Fetched => Self::Fetched,
            SourceStatus::Failed => Self::Failed,
        }
    }
}

impl From<SourceStatusRow> for SourceStatus {
    fn from(row: SourceStatusRow) -> Self {
        match row {
            SourceStatusRow::Fetched => Self::Fetched,
            SourceStatusRow::Failed => Self::Failed,
        }
    }
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum StepStateRow {
    #[column(variant = "completed")]
    Completed,
    #[column(variant = "failed")]
    Failed,
}

impl From<StepState> for StepStateRow {
    fn from(state: StepState) -> Self {
        match state {
            StepState::Completed => Self::Completed,
            StepState::Failed => Self::Failed,
        }
    }
}

impl From<StepStateRow> for StepState {
    fn from(row: StepStateRow) -> Self {
        match row {
            StepStateRow::Completed => Self::Completed,
            StepStateRow::Failed => Self::Failed,
        }
    }
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum CitationVerdictRow {
    #[column(variant = "supported")]
    Supported,
    #[column(variant = "missing_passage")]
    MissingPassage,
    #[column(variant = "unsupported_attribution")]
    UnsupportedAttribution,
    #[column(variant = "failed_source")]
    FailedSource,
    #[column(variant = "uncited_claim")]
    UncitedClaim,
}

impl From<CitationVerdictKind> for CitationVerdictRow {
    fn from(verdict: CitationVerdictKind) -> Self {
        match verdict {
            CitationVerdictKind::Supported => Self::Supported,
            CitationVerdictKind::MissingPassage => Self::MissingPassage,
            CitationVerdictKind::UnsupportedAttribution => Self::UnsupportedAttribution,
            CitationVerdictKind::FailedSource => Self::FailedSource,
            CitationVerdictKind::UncitedClaim => Self::UncitedClaim,
        }
    }
}

impl From<CitationVerdictRow> for CitationVerdictKind {
    fn from(row: CitationVerdictRow) -> Self {
        match row {
            CitationVerdictRow::Supported => Self::Supported,
            CitationVerdictRow::MissingPassage => Self::MissingPassage,
            CitationVerdictRow::UnsupportedAttribution => Self::UnsupportedAttribution,
            CitationVerdictRow::FailedSource => Self::FailedSource,
            CitationVerdictRow::UncitedClaim => Self::UncitedClaim,
        }
    }
}

#[derive(Debug, Model)]
#[table = "deep_research_run"]
pub(super) struct DeepResearchRunRow {
    #[key]
    pub(super) run_id: String,
    pub(super) question: String,
    pub(super) depth: DeepResearchDepthRow,
    pub(super) parent_session_id: Option<String>,
    pub(super) context_brief: Option<String>,
    pub(super) parallel: bool,
    pub(super) token_budget: i64,
    pub(super) reserve_percent: i64,
    pub(super) max_rounds: i64,
    pub(super) max_parallel_scouts: i64,
    pub(super) max_fetches_per_round: i64,
    pub(super) max_tool_calls: i64,
    pub(super) max_no_progress: i64,
    pub(super) max_failed_attempts: i64,
    pub(super) state: DeepResearchRunStateRow,
    pub(super) stop_reason: Option<StopReasonRow>,
    pub(super) failure_reason: Option<String>,
    pub(super) current_round: i64,
    pub(super) consecutive_no_progress: i64,
    pub(super) consecutive_failures: i64,
    pub(super) report_markdown: Option<String>,
    pub(super) report_json: Option<String>,
    pub(super) created_at_ms: TimestampMs,
    pub(super) updated_at_ms: TimestampMs,
    pub(super) ended_at_ms: Option<TimestampMs>,
}

#[derive(Debug, Model)]
#[table = "deep_research_outline_section"]
pub(super) struct DeepResearchOutlineSectionRow {
    #[key]
    pub(super) run_id: String,
    #[key]
    pub(super) position: i64,
    pub(super) heading: String,
}

#[derive(Debug, Model)]
#[table = "deep_research_gap"]
pub(super) struct DeepResearchGapRow {
    #[key]
    pub(super) gap_id: String,
    pub(super) description: String,
    pub(super) priority: i64,
    pub(super) status: GapStatusRow,
    pub(super) evidence_summary: Option<String>,
    pub(super) created_round: i64,
    pub(super) updated_round: i64,
}

#[derive(Debug, Model)]
#[table = "deep_research_source"]
pub(super) struct DeepResearchSourceRow {
    #[key]
    pub(super) canonical_locator: String,
    pub(super) raw_locator: String,
    pub(super) source_kind: SourceKindRow,
    pub(super) tool_name: String,
    pub(super) title: Option<String>,
    pub(super) status: SourceStatusRow,
    pub(super) http_status: Option<i64>,
    pub(super) revision: Option<String>,
    pub(super) error_detail: Option<String>,
    pub(super) fetched_at_ms: TimestampMs,
}

#[derive(Debug, Model)]
#[table = "deep_research_passage"]
pub(super) struct DeepResearchPassageRow {
    #[key]
    pub(super) passage_id: String,
    #[index]
    pub(super) canonical_locator: String,
    pub(super) excerpt_span: String,
    pub(super) byte_len: i64,
    pub(super) file_rel_path: String,
    pub(super) created_at_ms: TimestampMs,
}

#[derive(Debug, Model)]
#[table = "deep_research_step"]
pub(super) struct DeepResearchStepRow {
    #[key]
    pub(super) step_key: String,
    pub(super) phase: String,
    pub(super) round_index: i64,
    pub(super) state: StepStateRow,
    pub(super) tokens_spent: i64,
    pub(super) tokens_estimated: bool,
    pub(super) tool_calls: i64,
    pub(super) result_payload: Option<String>,
    pub(super) created_at_ms: TimestampMs,
}

#[derive(Debug, Model)]
#[table = "deep_research_verification"]
pub(super) struct DeepResearchVerificationRow {
    #[key]
    #[auto]
    pub(super) claim_seq: i64,
    #[index]
    pub(super) pass_number: i64,
    pub(super) section_heading: String,
    pub(super) claim_text: String,
    pub(super) verdict: CitationVerdictRow,
    pub(super) rationale: String,
}

#[derive(Debug, Model)]
#[table = "deep_research_verification_citation"]
pub(super) struct DeepResearchVerificationCitationRow {
    #[key]
    pub(super) claim_seq: i64,
    #[key]
    pub(super) position: i64,
    pub(super) passage_id: String,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    DeepResearchRunRow::register(set);
    DeepResearchOutlineSectionRow::register(set);
    DeepResearchGapRow::register(set);
    DeepResearchSourceRow::register(set);
    DeepResearchPassageRow::register(set);
    DeepResearchStepRow::register(set);
    DeepResearchVerificationRow::register(set);
    DeepResearchVerificationCitationRow::register(set);
}
