use lh_core::api::session::{TaskState, TaskSummary};
use lh_core::api::storage::TimestampMs;

#[derive(Clone, Debug)]
pub struct TaskOutput {
    pub summary: TaskSummary,
    pub command: String,
    pub started_at: Option<TimestampMs>,
    pub ended_at: Option<TimestampMs>,
    pub output: Option<String>,
}

impl TaskOutput {
    pub fn duration_ms(&self, now: TimestampMs) -> Option<u64> {
        let started = self.started_at?;
        if let Some(ended) = self.ended_at {
            return Some(ended.0.saturating_sub(started.0).max(0) as u64);
        }
        if self.summary.state == TaskState::Running {
            return Some(now.0.saturating_sub(started.0).max(0) as u64);
        }
        None
    }
}
