use toasty::Model;
use toasty::schema::Model as _;

use crate::{session_events::WorkflowRunState, store::TimestampMs};

use super::script::WorkflowOrigin;

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum WorkflowOriginRow {
    #[column(variant = "user")]
    User,
    #[column(variant = "project")]
    Project,
    #[column(variant = "model")]
    Model,
}

impl From<WorkflowOrigin> for WorkflowOriginRow {
    fn from(origin: WorkflowOrigin) -> Self {
        match origin {
            WorkflowOrigin::User => Self::User,
            WorkflowOrigin::Project => Self::Project,
            WorkflowOrigin::Model => Self::Model,
        }
    }
}

impl From<WorkflowOriginRow> for WorkflowOrigin {
    fn from(row: WorkflowOriginRow) -> Self {
        match row {
            WorkflowOriginRow::User => Self::User,
            WorkflowOriginRow::Project => Self::Project,
            WorkflowOriginRow::Model => Self::Model,
        }
    }
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum WorkflowRunStateRow {
    #[column(variant = "running")]
    Running,
    #[column(variant = "completed")]
    Completed,
    #[column(variant = "failed")]
    Failed,
    #[column(variant = "interrupted")]
    Interrupted,
}

impl From<WorkflowRunState> for WorkflowRunStateRow {
    fn from(state: WorkflowRunState) -> Self {
        match state {
            WorkflowRunState::Running => Self::Running,
            WorkflowRunState::Completed => Self::Completed,
            WorkflowRunState::Failed => Self::Failed,
            WorkflowRunState::Interrupted => Self::Interrupted,
        }
    }
}

impl From<WorkflowRunStateRow> for WorkflowRunState {
    fn from(row: WorkflowRunStateRow) -> Self {
        match row {
            WorkflowRunStateRow::Running => Self::Running,
            WorkflowRunStateRow::Completed => Self::Completed,
            WorkflowRunStateRow::Failed => Self::Failed,
            WorkflowRunStateRow::Interrupted => Self::Interrupted,
        }
    }
}

#[derive(Debug, Model)]
#[table = "workflow_run"]
pub(super) struct WorkflowRunRow {
    #[key]
    pub(super) run_id: String,
    pub(super) name: String,
    pub(super) origin: WorkflowOriginRow,
    pub(super) script: String,
    pub(super) arguments: String,
    pub(super) backend: Option<String>,
    pub(super) budget_tokens: Option<i64>,
    #[index]
    pub(super) state: WorkflowRunStateRow,
    pub(super) result: Option<String>,
    pub(super) created_at_ms: TimestampMs,
    pub(super) ended_at_ms: Option<TimestampMs>,
}

#[derive(Debug, Model)]
#[table = "workflow_child"]
pub(super) struct WorkflowChildRow {
    #[key]
    pub(super) run_id: String,
    #[key]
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
