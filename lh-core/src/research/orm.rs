use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

#[derive(Debug, Model)]
#[table = "research_run"]
pub(super) struct ResearchRunRow {
    #[key]
    pub(super) run_id: String,
    pub(super) question: String,
    pub(super) depth: String,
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
    pub(super) state: String,
    pub(super) stop_reason: Option<String>,
    pub(super) current_round: i64,
    pub(super) consecutive_no_progress: i64,
    pub(super) consecutive_failures: i64,
    pub(super) outline_json: Option<String>,
    pub(super) report_markdown: Option<String>,
    pub(super) report_json: Option<String>,
    pub(super) created_at_ms: TimestampMs,
    pub(super) updated_at_ms: TimestampMs,
    pub(super) ended_at_ms: Option<TimestampMs>,
}

#[derive(Debug, Model)]
#[table = "research_gap"]
pub(super) struct ResearchGapRow {
    #[key]
    pub(super) gap_id: String,
    pub(super) description: String,
    pub(super) priority: i64,
    pub(super) status: String,
    pub(super) evidence_summary: Option<String>,
    pub(super) created_round: i64,
    pub(super) updated_round: i64,
}

#[derive(Debug, Model)]
#[table = "research_source"]
pub(super) struct ResearchSourceRow {
    #[key]
    pub(super) canonical_locator: String,
    pub(super) raw_locator: String,
    pub(super) source_kind: String,
    pub(super) tool_name: String,
    pub(super) title: Option<String>,
    pub(super) status: String,
    pub(super) http_status: Option<i64>,
    pub(super) revision: Option<String>,
    pub(super) error_detail: Option<String>,
    pub(super) fetched_at_ms: TimestampMs,
}

#[derive(Debug, Model)]
#[table = "research_passage"]
pub(super) struct ResearchPassageRow {
    #[key]
    pub(super) passage_id: String,
    pub(super) canonical_locator: String,
    pub(super) source_kind: String,
    pub(super) title: Option<String>,
    pub(super) excerpt_span: String,
    pub(super) byte_len: i64,
    pub(super) file_rel_path: String,
    pub(super) created_at_ms: TimestampMs,
}

#[derive(Debug, Model)]
#[table = "research_step"]
pub(super) struct ResearchStepRow {
    #[key]
    pub(super) step_key: String,
    pub(super) phase: String,
    pub(super) round_index: i64,
    pub(super) state: String,
    pub(super) tokens_spent: i64,
    pub(super) tokens_estimated: bool,
    pub(super) tool_calls: i64,
    pub(super) result_payload: Option<String>,
    pub(super) created_at_ms: TimestampMs,
}

#[derive(Debug, Model)]
#[table = "research_verification"]
pub(super) struct ResearchVerificationRow {
    #[key]
    #[auto]
    pub(super) claim_seq: i64,
    pub(super) pass_number: i64,
    pub(super) section_heading: String,
    pub(super) claim_text: String,
    pub(super) verdict: String,
    pub(super) cited_passages_json: String,
    pub(super) rationale: String,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    ResearchRunRow::register(set);
    ResearchGapRow::register(set);
    ResearchSourceRow::register(set);
    ResearchPassageRow::register(set);
    ResearchStepRow::register(set);
    ResearchVerificationRow::register(set);
}
