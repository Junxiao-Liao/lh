use toasty::Model;
use toasty::schema::Model as _;

use crate::{
    session_events::{TaskDisposition, TaskState},
    store::TimestampMs,
};

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum TaskDispositionRow {
    #[column(variant = "background")]
    Background,
    #[column(variant = "monitor")]
    Monitor,
}

impl From<TaskDisposition> for TaskDispositionRow {
    fn from(disposition: TaskDisposition) -> Self {
        match disposition {
            TaskDisposition::Background => Self::Background,
            TaskDisposition::Monitor => Self::Monitor,
        }
    }
}

impl From<TaskDispositionRow> for TaskDisposition {
    fn from(row: TaskDispositionRow) -> Self {
        match row {
            TaskDispositionRow::Background => Self::Background,
            TaskDispositionRow::Monitor => Self::Monitor,
        }
    }
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum TaskStateRow {
    #[column(variant = "queued")]
    Queued,
    #[column(variant = "running")]
    Running,
    #[column(variant = "completed")]
    Completed,
    #[column(variant = "failed")]
    Failed,
    #[column(variant = "interrupted")]
    Interrupted,
    #[column(variant = "unknown")]
    Unknown,
}

impl From<TaskState> for TaskStateRow {
    fn from(state: TaskState) -> Self {
        match state {
            TaskState::Queued => Self::Queued,
            TaskState::Running => Self::Running,
            TaskState::Completed => Self::Completed,
            TaskState::Failed => Self::Failed,
            TaskState::Interrupted => Self::Interrupted,
            TaskState::Unknown => Self::Unknown,
        }
    }
}

impl From<TaskStateRow> for TaskState {
    fn from(row: TaskStateRow) -> Self {
        match row {
            TaskStateRow::Queued => Self::Queued,
            TaskStateRow::Running => Self::Running,
            TaskStateRow::Completed => Self::Completed,
            TaskStateRow::Failed => Self::Failed,
            TaskStateRow::Interrupted => Self::Interrupted,
            TaskStateRow::Unknown => Self::Unknown,
        }
    }
}

#[derive(Debug, Model)]
#[table = "background_task"]
pub(super) struct BackgroundTaskRow {
    #[key]
    pub(super) task_id: String,
    pub(super) command: String,
    pub(super) description: Option<String>,
    pub(super) disposition: TaskDispositionRow,
    #[index]
    pub(super) state: TaskStateRow,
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
