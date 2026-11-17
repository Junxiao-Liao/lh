use std::sync::Arc;

use crate::{
    session_events::{EventSink, SessionEvent},
    session_plan::{PlanEntry, PlanWriter, SessionPlan, SessionPlanError},
    store::TimestampMs,
};

/// The emitting plan writer: one write-and-notify path shared by the plan
/// tool and the runner's user-edit capability. The durable write lands first;
/// the live event follows only a committed replace.
pub(super) struct PlanUpdates {
    plan: SessionPlan,
    events: Arc<dyn EventSink>,
}

impl PlanUpdates {
    pub(super) fn new(plan: SessionPlan, events: Arc<dyn EventSink>) -> Self {
        Self { plan, events }
    }
}

#[async_trait::async_trait]
impl PlanWriter for PlanUpdates {
    async fn replace_plan(
        &self,
        entries: Vec<PlanEntry>,
        now: TimestampMs,
    ) -> Result<(), SessionPlanError> {
        self.plan.replace(entries.clone(), now).await?;
        self.events.emit(SessionEvent::PlanUpdated { entries });
        Ok(())
    }
}