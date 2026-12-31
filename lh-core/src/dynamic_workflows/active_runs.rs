use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio_util::sync::CancellationToken;

use crate::session_events::DynamicWorkflowRunId;

struct RunControl {
    stop: CancellationToken,
    agent_stops: UnboundedSender<i64>,
}

#[derive(Default)]
pub struct ActiveDynamicWorkflows(Mutex<HashMap<DynamicWorkflowRunId, RunControl>>);

pub(super) struct ActiveRun {
    active: Arc<ActiveDynamicWorkflows>,
    run_id: DynamicWorkflowRunId,
    pub stop: CancellationToken,
}

impl ActiveDynamicWorkflows {
    pub(super) fn begin(
        self: &Arc<Self>,
        run_id: &DynamicWorkflowRunId,
        session_cancel: &CancellationToken,
    ) -> Option<(ActiveRun, UnboundedReceiver<i64>)> {
        let mut runs = self.lock();
        if runs.contains_key(run_id) {
            return None;
        }
        let stop = session_cancel.child_token();
        let (agent_stops, requested_stops) = unbounded_channel();
        runs.insert(
            run_id.clone(),
            RunControl {
                stop: stop.clone(),
                agent_stops,
            },
        );
        let run = ActiveRun {
            active: Arc::clone(self),
            run_id: run_id.clone(),
            stop,
        };
        Some((run, requested_stops))
    }

    pub(crate) fn stop_run(&self, run_id: &DynamicWorkflowRunId) -> bool {
        self.lock()
            .get(run_id)
            .map(|run| run.stop.cancel())
            .is_some()
    }

    pub(crate) fn stop_agent(&self, run_id: &DynamicWorkflowRunId, start_order: i64) -> bool {
        self.lock()
            .get(run_id)
            .is_some_and(|run| run.agent_stops.send(start_order).is_ok())
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<DynamicWorkflowRunId, RunControl>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Drop for ActiveRun {
    fn drop(&mut self) {
        self.stop.cancel();
        self.active.lock().remove(&self.run_id);
    }
}
