use super::{error::SessionPlanError, plan_entry::PlanEntry};
use crate::store::TimestampMs;

#[async_trait::async_trait]
pub(crate) trait PlanWriter: Send + Sync {
    async fn replace_plan(
        &self,
        entries: Vec<PlanEntry>,
        now: TimestampMs,
    ) -> Result<(), SessionPlanError>;
}
