use toasty::Model;
use toasty::schema::Model as _;

use super::goal::{Goal, GoalLimits, GoalStatus};
use crate::store::TimestampMs;

pub(super) const ONLY_ROW: i64 = 1;

#[derive(Debug, Model)]
#[table = "session_goal"]
pub(super) struct SessionGoalRow {
    #[key]
    pub(super) id: i64,
    pub(super) objective: String,
    pub(super) status: GoalStatus,
    pub(super) criteria: String,
    pub(super) progress_note: String,
    pub(super) turns: i64,
    pub(super) max_turns: i64,
    pub(super) turns_without_progress: i64,
    pub(super) max_turns_without_progress: i64,
    pub(super) started_at_ms: TimestampMs,
    pub(super) updated_at_ms: TimestampMs,
}

impl From<SessionGoalRow> for Goal {
    fn from(row: SessionGoalRow) -> Self {
        Self {
            objective: row.objective,
            status: row.status,
            criteria: row.criteria,
            progress_note: row.progress_note,
            turns: row.turns,
            turns_without_progress: row.turns_without_progress,
            limits: GoalLimits {
                turns: row.max_turns,
                turns_without_progress: row.max_turns_without_progress,
            },
            started_at: row.started_at_ms,
            updated_at: row.updated_at_ms,
        }
    }
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    SessionGoalRow::register(set);
}
