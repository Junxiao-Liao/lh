use super::{error::SessionPlanError, plan_entry::PlanEntry};
use crate::store::TimestampMs;

/// The plan write capability: replace the session's whole checklist. The
/// composition root hands the emitting implementation to the plan tool and
/// the runner, so every write path notifies the frontend the same way.
#[async_trait::async_trait]
pub trait PlanWriter: Send + Sync {
    async fn replace_plan(
        &self,
        entries: Vec<PlanEntry>,
        now: TimestampMs,
    ) -> Result<(), SessionPlanError>;
}