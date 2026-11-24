use rust_i18n::t;

use super::{
    error::AgentsError,
    orm::ChildRunRow,
    strings::{
        OPERATION_LIST_CHILDREN, OPERATION_READ_CHILD, OPERATION_RECONCILE_CHILDREN,
        OPERATION_RECORD_CHILD, OPERATION_UPDATE_CHILD,
    },
};
use crate::{
    session_events::{ChildDisposition, ChildSummary, TaskState},
    store::{SessionDatabase, SessionId, TimestampMs, failure},
};

/// The durable record of one delegation run in the parent session. The child
/// process is not durable: a record left active by a dead owner is reconciled
/// to interrupted when the parent opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildRunRecord {
    pub child_id: SessionId,
    pub backend: String,
    pub agent: String,
    pub label: String,
    pub disposition: ChildDisposition,
    pub state: TaskState,
    pub model: String,
    pub native_session_id: Option<String>,
    pub created_at: TimestampMs,
    pub started_at: Option<TimestampMs>,
    pub ended_at: Option<TimestampMs>,
}

impl ChildRunRecord {
    pub fn summary(&self) -> ChildSummary {
        ChildSummary {
            child_id: self.child_id.clone(),
            agent: self.agent.clone(),
            label: self.label.clone(),
            disposition: self.disposition,
            state: self.state,
            model: self.model.clone(),
        }
    }
}

#[derive(Clone)]
pub struct ChildRuns {
    database: SessionDatabase,
}

impl ChildRuns {
    pub fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub async fn record(&self, record: &ChildRunRecord) -> Result<(), AgentsError> {
        let mut db = self.database.db();
        toasty::create!(ChildRunRow {
            child_id: record.child_id.as_str(),
            backend: record.backend.as_str(),
            agent: record.agent.as_str(),
            label: record.label.as_str(),
            disposition: record.disposition.as_str(),
            state: record.state.as_str(),
            model: record.model.as_str(),
            native_session_id: record.native_session_id.clone(),
            created_at_ms: record.created_at,
            started_at_ms: record.started_at,
            ended_at_ms: record.ended_at,
        })
        .exec(&mut db)
        .await
        .map_err(failure::<AgentsError>(
            self.database.path(),
            t!(OPERATION_RECORD_CHILD).to_string(),
        ))?;
        Ok(())
    }

    pub async fn child(&self, child_id: &SessionId) -> Result<Option<ChildRunRecord>, AgentsError> {
        let mut db = self.database.db();
        let row = ChildRunRow::filter_by_child_id(child_id.as_str())
            .exec(&mut db)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_READ_CHILD).to_string(),
            ))?
            .into_iter()
            .next();
        row.map(TryInto::try_into).transpose()
    }

    pub async fn active(&self) -> Result<Vec<ChildRunRecord>, AgentsError> {
        let mut db = self.database.db();
        let rows = ChildRunRow::all()
            .exec(&mut db)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_LIST_CHILDREN).to_string(),
            ))?;
        let mut records = Vec::new();
        for row in rows {
            let record: ChildRunRecord = row.try_into()?;
            if record.state.is_active() {
                records.push(record);
            }
        }
        records.sort_by_key(|record| std::cmp::Reverse(record.created_at));
        Ok(records)
    }

    pub async fn set_state(
        &self,
        child_id: &SessionId,
        state: TaskState,
        started_at: Option<TimestampMs>,
        ended_at: Option<TimestampMs>,
    ) -> Result<(), AgentsError> {
        let mut db = self.database.db();
        ChildRunRow::filter_by_child_id(child_id.as_str())
            .update()
            .state(state.as_str())
            .started_at_ms(started_at)
            .ended_at_ms(ended_at)
            .exec(&mut db)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_UPDATE_CHILD).to_string(),
            ))?;
        Ok(())
    }

    /// A continuation reuses the child's record: the new task's label,
    /// disposition and model replace the old ones and the run queues again.
    pub async fn restart(
        &self,
        child_id: &SessionId,
        label: &str,
        disposition: ChildDisposition,
        model: &str,
    ) -> Result<(), AgentsError> {
        let mut db = self.database.db();
        ChildRunRow::filter_by_child_id(child_id.as_str())
            .update()
            .label(label)
            .disposition(disposition.as_str())
            .model(model)
            .state(TaskState::Queued.as_str())
            .started_at_ms(None)
            .ended_at_ms(None)
            .exec(&mut db)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_UPDATE_CHILD).to_string(),
            ))?;
        Ok(())
    }

    /// Records the external harness's native session id once its adapter
    /// session opens, so a continuation can reattach.
    pub async fn set_native_session_id(
        &self,
        child_id: &SessionId,
        native_session_id: &str,
    ) -> Result<(), AgentsError> {
        let mut db = self.database.db();
        ChildRunRow::filter_by_child_id(child_id.as_str())
            .update()
            .native_session_id(Some(native_session_id.to_owned()))
            .exec(&mut db)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_UPDATE_CHILD).to_string(),
            ))?;
        Ok(())
    }

    pub async fn set_disposition(
        &self,
        child_id: &SessionId,
        disposition: ChildDisposition,
    ) -> Result<(), AgentsError> {
        let mut db = self.database.db();
        ChildRunRow::filter_by_child_id(child_id.as_str())
            .update()
            .disposition(disposition.as_str())
            .exec(&mut db)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_UPDATE_CHILD).to_string(),
            ))?;
        Ok(())
    }

    pub async fn set_end(
        &self,
        child_id: &SessionId,
        state: TaskState,
        disposition: ChildDisposition,
        ended_at: TimestampMs,
    ) -> Result<(), AgentsError> {
        let mut db = self.database.db();
        ChildRunRow::filter_by_child_id(child_id.as_str())
            .update()
            .state(state.as_str())
            .disposition(disposition.as_str())
            .ended_at_ms(Some(ended_at))
            .exec(&mut db)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_UPDATE_CHILD).to_string(),
            ))?;
        Ok(())
    }

    /// A fresh owner reconciles records left active by a dead process: the
    /// child turn is gone, so the run is interrupted, never silently running.
    pub async fn reconcile_interrupted(&self, now: TimestampMs) -> Result<usize, AgentsError> {
        let active = self.active().await?;
        let mut db = self.database.db();
        for record in &active {
            ChildRunRow::filter_by_child_id(record.child_id.as_str())
                .update()
                .state(TaskState::Interrupted.as_str())
                .ended_at_ms(Some(now))
                .exec(&mut db)
                .await
                .map_err(failure::<AgentsError>(
                    self.database.path(),
                    t!(OPERATION_RECONCILE_CHILDREN).to_string(),
                ))?;
        }
        Ok(active.len())
    }
}

impl TryFrom<ChildRunRow> for ChildRunRecord {
    type Error = AgentsError;

    fn try_from(row: ChildRunRow) -> Result<Self, Self::Error> {
        Ok(Self {
            child_id: SessionId::new(row.child_id)?,
            backend: row.backend,
            agent: row.agent,
            label: row.label,
            disposition: ChildDisposition::parse(&row.disposition).ok_or_else(|| {
                AgentsError::InvalidDisposition {
                    value: row.disposition.clone(),
                }
            })?,
            state: TaskState::parse(&row.state)
                .ok_or_else(|| AgentsError::InvalidState {
                    value: row.state.clone(),
                })?,
            model: row.model,
            native_session_id: row.native_session_id,
            created_at: row.created_at_ms,
            started_at: row.started_at_ms,
            ended_at: row.ended_at_ms,
        })
    }
}