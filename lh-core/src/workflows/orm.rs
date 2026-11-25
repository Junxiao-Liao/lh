use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

#[derive(Debug, Model)]
#[table = "workflow_run"]
pub(super) struct WorkflowRunRow {
    #[key]
    pub(super) run_id: String,
    pub(super) name: String,
    pub(super) origin: String,
    pub(super) script: String,
    pub(super) arguments: String,
    pub(super) backend: Option<String>,
    pub(super) budget_tokens: Option<i64>,
    pub(super) state: String,
    pub(super) result: Option<String>,
    pub(super) created_at_ms: TimestampMs,
    pub(super) ended_at_ms: Option<TimestampMs>,
}

#[derive(Debug, Model)]
#[table = "workflow_child"]
pub(super) struct WorkflowChildRow {
    #[key]
    #[auto]
    pub(super) child_seq: i64,
    pub(super) run_id: String,
    pub(super) start_order: i64,
    pub(super) prompt_digest: String,
    pub(super) child_session_id: String,
    pub(super) agent: String,
    pub(super) label: String,
    pub(super) report: Option<String>,
    pub(super) created_at_ms: TimestampMs,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    WorkflowRunRow::register(set);
    WorkflowChildRow::register(set);
}