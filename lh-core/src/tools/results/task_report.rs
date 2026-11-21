//! The task facts a bash result carries: which task a background or detached
//! run became, its state, and the cursor a later query continues from. The
//! vocabulary lives with the live events; this file owns only its place in
//! the stored result shape.

use serde::{Deserialize, Serialize};

use crate::session_events::{TaskDisposition, TaskId, TaskState};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskReport {
    pub task_id: TaskId,
    pub disposition: TaskDisposition,
    pub state: TaskState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// The byte cursor a query result serves up to; absent on a start result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<u64>,
}