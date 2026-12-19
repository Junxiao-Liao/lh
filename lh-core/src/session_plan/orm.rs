use toasty::Model;
use toasty::schema::Model as _;

use super::plan_entry::{PlanEntryPriority, PlanEntryStatus};
use crate::store::TimestampMs;

#[derive(Debug, Model)]
#[table = "plan_entry"]
pub(super) struct PlanEntryRow {
    #[key]
    pub(super) position: i64,
    pub(super) content: String,
    pub(super) priority: PlanEntryPriority,
    pub(super) status: PlanEntryStatus,
    pub(super) updated_at_ms: TimestampMs,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    PlanEntryRow::register(set);
}
