use std::sync::Arc;

use crate::{
    session_events::{EventSink, SessionEvent},
    session_plan::{PlanEntry, PlanWriter, SessionPlan, SessionPlanError},
    store::TimestampMs,
};

pub(in crate::session::turn_loop) struct PlanUpdates {
    plan: SessionPlan,
    events: Arc<dyn EventSink>,
}

impl PlanUpdates {
    pub(in crate::session::turn_loop) fn new(
        plan: SessionPlan,
        events: Arc<dyn EventSink>,
    ) -> Self {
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
