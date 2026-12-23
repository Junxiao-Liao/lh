use rust_i18n::t;

use super::{
    error::BackgroundTaskError,
    orm::{BackgroundTaskRow, TaskDispositionRow, TaskStateRow},
    strings::{
        OPERATION_LIST_TASKS, OPERATION_READ_TASK, OPERATION_RECONCILE_TASKS,
        OPERATION_RECORD_TASK, OPERATION_UPDATE_TASK,
    },
};
use crate::{
    session_events::{TaskDisposition, TaskId, TaskState, TaskSummary},
    store::{SessionDatabase, TimestampMs, begin_write_tx, failure},
};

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
pub(crate) struct TaskStore {
    database: SessionDatabase,
}

impl TaskStore {
    pub(crate) fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub(crate) async fn record(&self, record: &TaskRecord) -> Result<(), BackgroundTaskError> {
        let mut db = self.database.db();
        toasty::create!(BackgroundTaskRow {
            task_id: record.task_id.as_str(),
            command: record.command.as_str(),
            description: record.description.clone(),
            disposition: TaskDispositionRow::from(record.disposition),
            state: TaskStateRow::from(record.state),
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

    pub(crate) async fn task(
        &self,
        task_id: &TaskId,
    ) -> Result<Option<TaskRecord>, BackgroundTaskError> {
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
        Ok(row.map(Into::into))
    }

    pub(crate) async fn active(&self) -> Result<Vec<TaskRecord>, BackgroundTaskError> {
        let mut db = self.database.db();
        let queued = BackgroundTaskRow::filter_by_state(TaskStateRow::Queued)
            .exec(&mut db)
            .await
            .map_err(failure::<BackgroundTaskError>(
                self.database.path(),
                t!(OPERATION_LIST_TASKS).to_string(),
            ))?;
        let running = BackgroundTaskRow::filter_by_state(TaskStateRow::Running)
            .exec(&mut db)
            .await
            .map_err(failure::<BackgroundTaskError>(
                self.database.path(),
                t!(OPERATION_LIST_TASKS).to_string(),
            ))?;
        let mut records: Vec<TaskRecord> =
            queued.into_iter().chain(running).map(Into::into).collect();
        records.sort_by_key(|record| std::cmp::Reverse(record.created_at));
        Ok(records)
    }

    pub(crate) async fn set_state(
        &self,
        task_id: &TaskId,
        state: TaskState,
        exit_code: Option<i32>,
        started_at: Option<TimestampMs>,
        ended_at: Option<TimestampMs>,
    ) -> Result<(), BackgroundTaskError> {
        let mut db = self.database.db();
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<BackgroundTaskError>(
                self.database.path(),
                t!(OPERATION_UPDATE_TASK).to_string(),
            ))?;
        let existing = BackgroundTaskRow::filter_by_task_id(task_id.as_str())
            .exec(&mut tx)
            .await
            .map_err(failure::<BackgroundTaskError>(
                self.database.path(),
                t!(OPERATION_UPDATE_TASK).to_string(),
            ))?
            .into_iter()
            .next();
        if let Some(existing) = existing {
            let effective_started_at = started_at.or(existing.started_at_ms);
            BackgroundTaskRow::filter_by_task_id(task_id.as_str())
                .update()
                .state(TaskStateRow::from(state))
                .exit_code(exit_code)
                .started_at_ms(effective_started_at)
                .ended_at_ms(ended_at)
                .exec(&mut tx)
                .await
                .map_err(failure::<BackgroundTaskError>(
                    self.database.path(),
                    t!(OPERATION_UPDATE_TASK).to_string(),
                ))?;
        }
        tx.commit().await.map_err(failure::<BackgroundTaskError>(
            self.database.path(),
            t!(OPERATION_UPDATE_TASK).to_string(),
        ))?;
        Ok(())
    }

    pub(crate) async fn mark_stall_notified(
        &self,
        task_id: &TaskId,
    ) -> Result<(), BackgroundTaskError> {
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

    pub(crate) async fn reconcile_interrupted(
        &self,
        now: TimestampMs,
    ) -> Result<usize, BackgroundTaskError> {
        let mut db = self.database.db();
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<BackgroundTaskError>(
                self.database.path(),
                t!(OPERATION_RECONCILE_TASKS).to_string(),
            ))?;
        let queued = BackgroundTaskRow::filter_by_state(TaskStateRow::Queued)
            .exec(&mut tx)
            .await
            .map_err(failure::<BackgroundTaskError>(
                self.database.path(),
                t!(OPERATION_RECONCILE_TASKS).to_string(),
            ))?;
        let running = BackgroundTaskRow::filter_by_state(TaskStateRow::Running)
            .exec(&mut tx)
            .await
            .map_err(failure::<BackgroundTaskError>(
                self.database.path(),
                t!(OPERATION_RECONCILE_TASKS).to_string(),
            ))?;
        let active: Vec<BackgroundTaskRow> = queued.into_iter().chain(running).collect();
        if active.is_empty() {
            tx.commit().await.map_err(failure::<BackgroundTaskError>(
                self.database.path(),
                t!(OPERATION_RECONCILE_TASKS).to_string(),
            ))?;
            return Ok(0);
        }
        for record in &active {
            BackgroundTaskRow::filter_by_task_id(record.task_id.as_str())
                .update()
                .state(TaskStateRow::Interrupted)
                .ended_at_ms(Some(now))
                .exec(&mut tx)
                .await
                .map_err(failure::<BackgroundTaskError>(
                    self.database.path(),
                    t!(OPERATION_RECONCILE_TASKS).to_string(),
                ))?;
        }
        tx.commit().await.map_err(failure::<BackgroundTaskError>(
            self.database.path(),
            t!(OPERATION_RECONCILE_TASKS).to_string(),
        ))?;
        Ok(active.len())
    }
}

impl From<BackgroundTaskRow> for TaskRecord {
    fn from(row: BackgroundTaskRow) -> Self {
        Self {
            task_id: TaskId::trusted(row.task_id),
            command: row.command,
            description: row.description,
            disposition: row.disposition.into(),
            state: row.state.into(),
            output_path: row.output_path,
            exit_code: row.exit_code,
            created_at: row.created_at_ms,
            started_at: row.started_at_ms,
            ended_at: row.ended_at_ms,
            stall_notified: row.stall_notified,
        }
    }
}
