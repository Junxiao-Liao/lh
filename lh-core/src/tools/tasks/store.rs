use rust_i18n::t;

use super::{
    error::BackgroundTaskError,
    orm::BackgroundTaskRow,
    strings::{
        OPERATION_LIST_TASKS, OPERATION_READ_TASK, OPERATION_RECONCILE_TASKS, OPERATION_RECORD_TASK,
        OPERATION_UPDATE_TASK,
    },
};
use crate::{
    session_events::{TaskDisposition, TaskId, TaskState, TaskSummary},
    store::{SessionDatabase, TimestampMs, failure},
};

/// The durable record of one background task. The process is not durable: a
/// record left active by a dead owner is reconciled to interrupted on resume.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskRecord {
    pub task_id: TaskId,
    pub command: String,
    pub description: Option<String>,
    pub disposition: TaskDisposition,
    pub state: TaskState,
    pub output_path: Option<String>,
    pub exit_code: Option<i32>,
    pub created_at: TimestampMs,
    pub started_at: Option<TimestampMs>,
    pub ended_at: Option<TimestampMs>,
    pub stall_notified: bool,
}

impl TaskRecord {
    /// The footer label: a monitor is shown by description, a background
    /// command by its command line.
    pub fn label(&self) -> String {
        self.description
            .clone()
            .unwrap_or_else(|| self.command.clone())
    }

    pub fn summary(&self) -> TaskSummary {
        TaskSummary {
            task_id: self.task_id.clone(),
            label: self.label(),
            disposition: self.disposition,
            state: self.state,
            exit_code: self.exit_code,
        }
    }
}

#[derive(Clone)]
pub struct TaskStore {
    database: SessionDatabase,
}

impl TaskStore {
    pub fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub async fn record(&self, record: &TaskRecord) -> Result<(), BackgroundTaskError> {
        let mut db = self.database.db();
        toasty::create!(BackgroundTaskRow {
            task_id: record.task_id.as_str(),
            command: record.command.as_str(),
            description: record.description.clone(),
            disposition: record.disposition.as_str(),
            state: record.state.as_str(),
            output_path: record.output_path.clone(),
            exit_code: record.exit_code,
            created_at_ms: record.created_at,
            started_at_ms: record.started_at,
            ended_at_ms: record.ended_at,
            stall_notified: record.stall_notified,
        })
        .exec(&mut db)
        .await
        .map_err(failure::<BackgroundTaskError>(
            self.database.path(),
            t!(OPERATION_RECORD_TASK).to_string(),
        ))?;
        Ok(())
    }

    pub async fn task(&self, task_id: &TaskId) -> Result<Option<TaskRecord>, BackgroundTaskError> {
        let mut db = self.database.db();
        let row = BackgroundTaskRow::filter_by_task_id(task_id.as_str())
            .exec(&mut db)
            .await
            .map_err(failure::<BackgroundTaskError>(
                self.database.path(),
                t!(OPERATION_READ_TASK).to_string(),
            ))?
            .into_iter()
            .next();
        row.map(TryInto::try_into).transpose()
    }

    /// Active tasks newest first, for the footer and the queue.
    pub async fn active(&self) -> Result<Vec<TaskRecord>, BackgroundTaskError> {
        let mut db = self.database.db();
        let rows = BackgroundTaskRow::all()
            .order_by(BackgroundTaskRow::fields().created_at_ms().desc())
            .exec(&mut db)
            .await
            .map_err(failure::<BackgroundTaskError>(
                self.database.path(),
                t!(OPERATION_LIST_TASKS).to_string(),
            ))?;
        let mut records = Vec::new();
        for row in rows {
            let record: TaskRecord = row.try_into()?;
            if record.state.is_active() {
                records.push(record);
            }
        }
        Ok(records)
    }

    pub async fn set_state(
        &self,
        task_id: &TaskId,
        state: TaskState,
        exit_code: Option<i32>,
        started_at: Option<TimestampMs>,
        ended_at: Option<TimestampMs>,
    ) -> Result<(), BackgroundTaskError> {
        let mut db = self.database.db();
        BackgroundTaskRow::filter_by_task_id(task_id.as_str())
            .update()
            .state(state.as_str())
            .exit_code(exit_code)
            .started_at_ms(started_at)
            .ended_at_ms(ended_at)
            .exec(&mut db)
            .await
            .map_err(failure::<BackgroundTaskError>(
                self.database.path(),
                t!(OPERATION_UPDATE_TASK).to_string(),
            ))?;
        Ok(())
    }

    pub async fn set_output_path(
        &self,
        task_id: &TaskId,
        output_path: &str,
    ) -> Result<(), BackgroundTaskError> {
        let mut db = self.database.db();
        BackgroundTaskRow::filter_by_task_id(task_id.as_str())
            .update()
            .output_path(Some(output_path.to_owned()))
            .exec(&mut db)
            .await
            .map_err(failure::<BackgroundTaskError>(
                self.database.path(),
                t!(OPERATION_UPDATE_TASK).to_string(),
            ))?;
        Ok(())
    }

    pub async fn mark_stall_notified(&self, task_id: &TaskId) -> Result<(), BackgroundTaskError> {
        let mut db = self.database.db();
        BackgroundTaskRow::filter_by_task_id(task_id.as_str())
            .update()
            .stall_notified(true)
            .exec(&mut db)
            .await
            .map_err(failure::<BackgroundTaskError>(
                self.database.path(),
                t!(OPERATION_UPDATE_TASK).to_string(),
            ))?;
        Ok(())
    }

    /// A fresh owner reconciles records left active by a dead process: the
    /// process is gone, so the tasks are interrupted, never silently running.
    pub async fn reconcile_interrupted(
        &self,
        now: TimestampMs,
    ) -> Result<usize, BackgroundTaskError> {
        let active = self.active().await?;
        let mut db = self.database.db();
        for record in &active {
            BackgroundTaskRow::filter_by_task_id(record.task_id.as_str())
                .update()
                .state(TaskState::Interrupted.as_str())
                .ended_at_ms(Some(now))
                .exec(&mut db)
                .await
                .map_err(failure::<BackgroundTaskError>(
                    self.database.path(),
                    t!(OPERATION_RECONCILE_TASKS).to_string(),
                ))?;
        }
        Ok(active.len())
    }
}

impl TryFrom<BackgroundTaskRow> for TaskRecord {
    type Error = BackgroundTaskError;

    fn try_from(row: BackgroundTaskRow) -> Result<Self, Self::Error> {
        let disposition = TaskDisposition::parse(&row.disposition).ok_or_else(|| {
            BackgroundTaskError::InvalidDisposition {
                value: row.disposition.clone(),
            }
        })?;
        let state = TaskState::parse(&row.state).ok_or_else(|| BackgroundTaskError::InvalidState {
            value: row.state.clone(),
        })?;
        Ok(Self {
            task_id: TaskId::trusted(row.task_id),
            command: row.command,
            description: row.description,
            disposition,
            state,
            output_path: row.output_path,
            exit_code: row.exit_code,
            created_at: row.created_at_ms,
            started_at: row.started_at_ms,
            ended_at: row.ended_at_ms,
            stall_notified: row.stall_notified,
        })
    }
}