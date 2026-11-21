use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

/// One background task. The record is durable; the process is not. Disposition
/// and state are stored as their protocol words; `output_path` is the
/// project-relative spool the task writes from its first byte.
#[derive(Debug, Model)]
#[table = "background_task"]
pub(super) struct BackgroundTaskRow {
    #[key]
    pub(super) task_id: String,
    pub(super) command: String,
    pub(super) description: Option<String>,
    pub(super) disposition: String,
    pub(super) state: String,
    pub(super) output_path: Option<String>,
    pub(super) exit_code: Option<i32>,
    pub(super) created_at_ms: TimestampMs,
    pub(super) started_at_ms: Option<TimestampMs>,
    pub(super) ended_at_ms: Option<TimestampMs>,
    pub(super) stall_notified: bool,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    BackgroundTaskRow::register(set);
}