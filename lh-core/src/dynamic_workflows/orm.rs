use toasty::Model;
use toasty::schema::Model as _;

use crate::{session_events::DynamicWorkflowRunState, store::TimestampMs};

use super::script::DynamicWorkflowOrigin;

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum DynamicWorkflowOriginRow {
    #[column(variant = "user")]
    User,
    #[column(variant = "project")]
    Project,
    #[column(variant = "model")]
    Model,
}

impl From<DynamicWorkflowOrigin> for DynamicWorkflowOriginRow {
    fn from(origin: DynamicWorkflowOrigin) -> Self {
        match origin {
            DynamicWorkflowOrigin::User => Self::User,
            DynamicWorkflowOrigin::Project => Self::Project,
            DynamicWorkflowOrigin::Model => Self::Model,
        }
    }
}

impl From<DynamicWorkflowOriginRow> for DynamicWorkflowOrigin {
    fn from(row: DynamicWorkflowOriginRow) -> Self {
        match row {
            DynamicWorkflowOriginRow::User => Self::User,
            DynamicWorkflowOriginRow::Project => Self::Project,
            DynamicWorkflowOriginRow::Model => Self::Model,
        }
    }
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum DynamicWorkflowRunStateRow {
    #[column(variant = "running")]
    Running,
    #[column(variant = "completed")]
    Completed,
    #[column(variant = "failed")]
    Failed,
    #[column(variant = "interrupted")]
    Interrupted,
}

impl From<DynamicWorkflowRunState> for DynamicWorkflowRunStateRow {
    fn from(state: DynamicWorkflowRunState) -> Self {
        match state {
            DynamicWorkflowRunState::Running => Self::Running,
            DynamicWorkflowRunState::Completed => Self::Completed,
            DynamicWorkflowRunState::Failed => Self::Failed,
            DynamicWorkflowRunState::Interrupted => Self::Interrupted,
        }
    }
}

impl From<DynamicWorkflowRunStateRow> for DynamicWorkflowRunState {
    fn from(row: DynamicWorkflowRunStateRow) -> Self {
        match row {
            DynamicWorkflowRunStateRow::Running => Self::Running,
            DynamicWorkflowRunStateRow::Completed => Self::Completed,
            DynamicWorkflowRunStateRow::Failed => Self::Failed,
            DynamicWorkflowRunStateRow::Interrupted => Self::Interrupted,
        }
    }
}

#[derive(Debug, Model)]
#[table = "dynamic_workflow_run"]
pub(super) struct DynamicWorkflowRunRow {
    #[key]
    pub(super) run_id: String,
    pub(super) name: String,
    pub(super) origin: DynamicWorkflowOriginRow,
    pub(super) script: String,
    pub(super) arguments: String,
    pub(super) backend: Option<String>,
    pub(super) budget_tokens: Option<i64>,
    #[index]
    pub(super) state: DynamicWorkflowRunStateRow,
    pub(super) result: Option<String>,
    pub(super) created_at_ms: TimestampMs,
    pub(super) ended_at_ms: Option<TimestampMs>,
}

#[derive(Debug, Model)]
#[table = "dynamic_workflow_child"]
pub(super) struct DynamicWorkflowChildRow {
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
    DynamicWorkflowRunRow::register(set);
    DynamicWorkflowChildRow::register(set);
}
