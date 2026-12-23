use toasty::Model;
use toasty::schema::Model as _;

use crate::{
    session_events::{ChildDisposition, TaskState},
    store::TimestampMs,
};

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum ChildDispositionRow {
    #[column(variant = "foreground")]
    Foreground,
    #[column(variant = "background")]
    Background,
}

impl From<ChildDisposition> for ChildDispositionRow {
    fn from(disposition: ChildDisposition) -> Self {
        match disposition {
            ChildDisposition::Foreground => Self::Foreground,
            ChildDisposition::Background => Self::Background,
        }
    }
}

impl From<ChildDispositionRow> for ChildDisposition {
    fn from(row: ChildDispositionRow) -> Self {
        match row {
            ChildDispositionRow::Foreground => Self::Foreground,
            ChildDispositionRow::Background => Self::Background,
        }
    }
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum ChildTaskStateRow {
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

impl From<TaskState> for ChildTaskStateRow {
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

impl From<ChildTaskStateRow> for TaskState {
    fn from(row: ChildTaskStateRow) -> Self {
        match row {
            ChildTaskStateRow::Queued => Self::Queued,
            ChildTaskStateRow::Running => Self::Running,
            ChildTaskStateRow::Completed => Self::Completed,
            ChildTaskStateRow::Failed => Self::Failed,
            ChildTaskStateRow::Interrupted => Self::Interrupted,
            ChildTaskStateRow::Unknown => Self::Unknown,
        }
    }
}

#[derive(Debug, Model)]
#[table = "child_run"]
pub(super) struct ChildRunRow {
    #[key]
    pub(super) child_id: String,
    pub(super) backend: String,
    pub(super) agent: String,
    pub(super) label: String,
    pub(super) disposition: ChildDispositionRow,
    #[index]
    pub(super) state: ChildTaskStateRow,
    pub(super) model: String,
    pub(super) native_session_id: Option<String>,
    pub(super) attempt: i64,
    pub(super) failure_reason: Option<String>,
    pub(super) resumable: bool,
    pub(super) created_at_ms: TimestampMs,
    pub(super) started_at_ms: Option<TimestampMs>,
    pub(super) ended_at_ms: Option<TimestampMs>,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    ChildRunRow::register(set);
}
