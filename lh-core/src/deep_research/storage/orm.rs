use toasty::Model;
use toasty::schema::Model as _;

use crate::{
    session_events::{DeepResearchDepth, DeepResearchRunState, StopReason},
    store::TimestampMs,
};

use crate::deep_research::{
    citation_types::CitationVerdictKind,
    types::{GapStatus, SourceKind, SourceStatus, StepState},
};

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(in crate::deep_research) enum DeepResearchDepthRow {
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
pub(in crate::deep_research) enum DeepResearchRunStateRow {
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
pub(in crate::deep_research) enum StopReasonRow {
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
pub(in crate::deep_research) enum GapStatusRow {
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
pub(in crate::deep_research) enum SourceKindRow {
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
pub(in crate::deep_research) enum SourceStatusRow {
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
pub(in crate::deep_research) enum StepStateRow {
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
pub(in crate::deep_research) enum CitationVerdictRow {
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
pub(in crate::deep_research) struct DeepResearchRunRow {
    #[key]
    pub(in crate::deep_research) run_id: String,
    pub(in crate::deep_research) question: String,
    pub(in crate::deep_research) depth: DeepResearchDepthRow,
    pub(in crate::deep_research) parent_session_id: Option<String>,
    pub(in crate::deep_research) context_brief: Option<String>,
    pub(in crate::deep_research) parallel: bool,
    pub(in crate::deep_research) token_budget: i64,
    pub(in crate::deep_research) reserve_percent: i64,
    pub(in crate::deep_research) max_rounds: i64,
    pub(in crate::deep_research) max_parallel_scouts: i64,
    pub(in crate::deep_research) max_fetches_per_round: i64,
    pub(in crate::deep_research) max_tool_calls: i64,
    pub(in crate::deep_research) max_no_progress: i64,
    pub(in crate::deep_research) max_failed_attempts: i64,
    pub(in crate::deep_research) state: DeepResearchRunStateRow,
    pub(in crate::deep_research) stop_reason: Option<StopReasonRow>,
    pub(in crate::deep_research) failure_reason: Option<String>,
    pub(in crate::deep_research) current_round: i64,
    pub(in crate::deep_research) consecutive_no_progress: i64,
    pub(in crate::deep_research) consecutive_failures: i64,
    pub(in crate::deep_research) report_markdown: Option<String>,
    pub(in crate::deep_research) report_json: Option<String>,
    pub(in crate::deep_research) created_at_ms: TimestampMs,
    pub(in crate::deep_research) updated_at_ms: TimestampMs,
    pub(in crate::deep_research) ended_at_ms: Option<TimestampMs>,
}

#[derive(Debug, Model)]
#[table = "deep_research_outline_section"]
pub(in crate::deep_research) struct DeepResearchOutlineSectionRow {
    #[key]
    pub(in crate::deep_research) run_id: String,
    #[key]
    pub(in crate::deep_research) position: i64,
    pub(in crate::deep_research) heading: String,
}

#[derive(Debug, Model)]
#[table = "deep_research_gap"]
pub(in crate::deep_research) struct DeepResearchGapRow {
    #[key]
    pub(in crate::deep_research) gap_id: String,
    pub(in crate::deep_research) description: String,
    pub(in crate::deep_research) priority: i64,
    pub(in crate::deep_research) status: GapStatusRow,
    pub(in crate::deep_research) evidence_summary: Option<String>,
    pub(in crate::deep_research) created_round: i64,
    pub(in crate::deep_research) updated_round: i64,
}

#[derive(Debug, Model)]
#[table = "deep_research_source"]
pub(in crate::deep_research) struct DeepResearchSourceRow {
    #[key]
    pub(in crate::deep_research) canonical_locator: String,
    pub(in crate::deep_research) raw_locator: String,
    pub(in crate::deep_research) source_kind: SourceKindRow,
    pub(in crate::deep_research) tool_name: String,
    pub(in crate::deep_research) title: Option<String>,
    pub(in crate::deep_research) status: SourceStatusRow,
    pub(in crate::deep_research) http_status: Option<i64>,
    pub(in crate::deep_research) revision: Option<String>,
    pub(in crate::deep_research) error_detail: Option<String>,
    pub(in crate::deep_research) fetched_at_ms: TimestampMs,
}

#[derive(Debug, Model)]
#[table = "deep_research_passage"]
pub(in crate::deep_research) struct DeepResearchPassageRow {
    #[key]
    pub(in crate::deep_research) passage_id: String,
    #[index]
    pub(in crate::deep_research) canonical_locator: String,
    pub(in crate::deep_research) excerpt_span: String,
    pub(in crate::deep_research) byte_len: i64,
    pub(in crate::deep_research) file_rel_path: String,
    pub(in crate::deep_research) created_at_ms: TimestampMs,
}

#[derive(Debug, Model)]
#[table = "deep_research_step"]
pub(in crate::deep_research) struct DeepResearchStepRow {
    #[key]
    pub(in crate::deep_research) step_key: String,
    pub(in crate::deep_research) phase: String,
    pub(in crate::deep_research) round_index: i64,
    pub(in crate::deep_research) state: StepStateRow,
    pub(in crate::deep_research) tokens_spent: i64,
    pub(in crate::deep_research) tokens_estimated: bool,
    pub(in crate::deep_research) tool_calls: i64,
    pub(in crate::deep_research) result_payload: Option<String>,
    pub(in crate::deep_research) created_at_ms: TimestampMs,
}

#[derive(Debug, Model)]
#[table = "deep_research_verification"]
pub(in crate::deep_research) struct DeepResearchVerificationRow {
    #[key]
    #[auto]
    pub(in crate::deep_research) claim_seq: i64,
    #[index]
    pub(in crate::deep_research) pass_number: i64,
    pub(in crate::deep_research) section_heading: String,
    pub(in crate::deep_research) claim_text: String,
    pub(in crate::deep_research) verdict: CitationVerdictRow,
    pub(in crate::deep_research) rationale: String,
}

#[derive(Debug, Model)]
#[table = "deep_research_verification_citation"]
pub(in crate::deep_research) struct DeepResearchVerificationCitationRow {
    #[key]
    pub(in crate::deep_research) claim_seq: i64,
    #[key]
    pub(in crate::deep_research) position: i64,
    pub(in crate::deep_research) passage_id: String,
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
