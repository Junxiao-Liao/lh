use rust_i18n::t;

use super::{
    error::AgentsError,
    orm::{ChildDispositionRow, ChildRunRow, ChildTaskStateRow},
    strings::{
        OPERATION_LIST_CHILDREN, OPERATION_READ_CHILD, OPERATION_RECONCILE_CHILDREN,
        OPERATION_RECORD_CHILD, OPERATION_UPDATE_CHILD,
    },
};
use crate::{
    session_events::{ChildDisposition, ChildSummary, TaskState},
    store::{SessionDatabase, SessionId, TimestampMs, begin_write_tx, failure},
};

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
    pub attempt: u32,
    pub failure_reason: Option<String>,
    pub resumable: bool,
    pub created_at: TimestampMs,
    pub started_at: Option<TimestampMs>,
    pub ended_at: Option<TimestampMs>,
}

pub(crate) struct ChildEndUpdate<'a> {
    pub state: TaskState,
    pub disposition: ChildDisposition,
    pub ended_at: TimestampMs,
    pub failure_reason: Option<&'a str>,
    pub resumable: bool,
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
            attempt: self.attempt,
            failure_reason: self.failure_reason.clone(),
            resumable: self.resumable,
        }
    }
}

#[derive(Clone)]
pub(crate) struct ChildRuns {
    database: SessionDatabase,
}

impl ChildRuns {
    pub(crate) fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub(crate) async fn record(&self, record: &ChildRunRecord) -> Result<(), AgentsError> {
        let mut db = self.database.db();
        toasty::create!(ChildRunRow {
            child_id: record.child_id.as_str(),
            backend: record.backend.as_str(),
            agent: record.agent.as_str(),
            label: record.label.as_str(),
            disposition: ChildDispositionRow::from(record.disposition),
            state: ChildTaskStateRow::from(record.state),
            model: record.model.as_str(),
            native_session_id: record.native_session_id.clone(),
            attempt: i64::from(record.attempt.max(1)),
            failure_reason: record.failure_reason.clone(),
            resumable: record.resumable,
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

    pub(crate) async fn child(
        &self,
        child_id: &SessionId,
    ) -> Result<Option<ChildRunRecord>, AgentsError> {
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

    pub(crate) async fn all(&self) -> Result<Vec<ChildRunRecord>, AgentsError> {
        let mut db = self.database.db();
        let rows = ChildRunRow::all()
            .exec(&mut db)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_LIST_CHILDREN).to_string(),
            ))?;
        let mut records = Vec::with_capacity(rows.len());
        for row in rows {
            records.push(row.try_into()?);
        }
        records.sort_by_key(|record: &ChildRunRecord| std::cmp::Reverse(record.created_at));
        Ok(records)
    }

    pub(crate) async fn active(&self) -> Result<Vec<ChildRunRecord>, AgentsError> {
        let mut db = self.database.db();
        let queued = ChildRunRow::filter_by_state(ChildTaskStateRow::Queued)
            .exec(&mut db)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_LIST_CHILDREN).to_string(),
            ))?;
        let running = ChildRunRow::filter_by_state(ChildTaskStateRow::Running)
            .exec(&mut db)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_LIST_CHILDREN).to_string(),
            ))?;
        let mut records = Vec::new();
        for row in queued.into_iter().chain(running) {
            records.push(row.try_into()?);
        }
        records.sort_by_key(|record: &ChildRunRecord| std::cmp::Reverse(record.created_at));
        Ok(records)
    }

    pub(crate) async fn set_state(
        &self,
        child_id: &SessionId,
        state: TaskState,
        started_at: Option<TimestampMs>,
        ended_at: Option<TimestampMs>,
    ) -> Result<(), AgentsError> {
        let mut db = self.database.db();
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_UPDATE_CHILD).to_string(),
            ))?;
        let existing = ChildRunRow::filter_by_child_id(child_id.as_str())
            .exec(&mut tx)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_UPDATE_CHILD).to_string(),
            ))?
            .into_iter()
            .next();
        if let Some(existing) = existing {
            let effective_started_at = started_at.or(existing.started_at_ms);
            ChildRunRow::filter_by_child_id(child_id.as_str())
                .update()
                .state(ChildTaskStateRow::from(state))
                .started_at_ms(effective_started_at)
                .ended_at_ms(ended_at)
                .exec(&mut tx)
                .await
                .map_err(failure::<AgentsError>(
                    self.database.path(),
                    t!(OPERATION_UPDATE_CHILD).to_string(),
                ))?;
        }
        tx.commit().await.map_err(failure::<AgentsError>(
            self.database.path(),
            t!(OPERATION_UPDATE_CHILD).to_string(),
        ))?;
        Ok(())
    }

    pub(crate) async fn restart(
        &self,
        child_id: &SessionId,
        label: &str,
        disposition: ChildDisposition,
        model: &str,
    ) -> Result<u32, AgentsError> {
        let mut db = self.database.db();
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_UPDATE_CHILD).to_string(),
            ))?;
        let existing = ChildRunRow::filter_by_child_id(child_id.as_str())
            .exec(&mut tx)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_UPDATE_CHILD).to_string(),
            ))?
            .into_iter()
            .next();
        let next_attempt = existing.as_ref().map_or(1, |row| row.attempt.max(1) + 1);
        ChildRunRow::filter_by_child_id(child_id.as_str())
            .update()
            .label(label)
            .disposition(ChildDispositionRow::from(disposition))
            .model(model)
            .state(ChildTaskStateRow::Queued)
            .attempt(next_attempt)
            .failure_reason(None)
            .resumable(false)
            .started_at_ms(None)
            .ended_at_ms(None)
            .exec(&mut tx)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_UPDATE_CHILD).to_string(),
            ))?;
        tx.commit().await.map_err(failure::<AgentsError>(
            self.database.path(),
            t!(OPERATION_UPDATE_CHILD).to_string(),
        ))?;
        Ok(next_attempt as u32)
    }

    pub(crate) async fn set_end(
        &self,
        child_id: &SessionId,
        update: ChildEndUpdate<'_>,
    ) -> Result<(), AgentsError> {
        let mut db = self.database.db();
        ChildRunRow::filter_by_child_id(child_id.as_str())
            .update()
            .state(ChildTaskStateRow::from(update.state))
            .disposition(ChildDispositionRow::from(update.disposition))
            .failure_reason(update.failure_reason.map(str::to_owned))
            .resumable(update.resumable)
            .ended_at_ms(Some(update.ended_at))
            .exec(&mut db)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_UPDATE_CHILD).to_string(),
            ))?;
        Ok(())
    }

    pub(crate) async fn reconcile_interrupted(
        &self,
        now: TimestampMs,
        failure_reason: &str,
    ) -> Result<Vec<ChildRunRecord>, AgentsError> {
        let mut db = self.database.db();
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_RECONCILE_CHILDREN).to_string(),
            ))?;
        let queued = ChildRunRow::filter_by_state(ChildTaskStateRow::Queued)
            .exec(&mut tx)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_RECONCILE_CHILDREN).to_string(),
            ))?;
        let running = ChildRunRow::filter_by_state(ChildTaskStateRow::Running)
            .exec(&mut tx)
            .await
            .map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_RECONCILE_CHILDREN).to_string(),
            ))?;
        let active: Vec<ChildRunRow> = queued.into_iter().chain(running).collect();
        if active.is_empty() {
            tx.commit().await.map_err(failure::<AgentsError>(
                self.database.path(),
                t!(OPERATION_RECONCILE_CHILDREN).to_string(),
            ))?;
            return Ok(Vec::new());
        }
        let mut reconciled = Vec::with_capacity(active.len());
        for record in active {
            let resumable = record.backend == super::BUILTIN_BACKEND;
            ChildRunRow::filter_by_child_id(record.child_id.as_str())
                .update()
                .state(ChildTaskStateRow::Interrupted)
                .failure_reason(Some(failure_reason.to_owned()))
                .resumable(resumable)
                .ended_at_ms(Some(now))
                .exec(&mut tx)
                .await
                .map_err(failure::<AgentsError>(
                    self.database.path(),
                    t!(OPERATION_RECONCILE_CHILDREN).to_string(),
                ))?;
            let mut converted: ChildRunRecord = record.try_into()?;
            converted.state = TaskState::Interrupted;
            converted.failure_reason = Some(failure_reason.to_owned());
            converted.resumable = resumable;
            converted.ended_at = Some(now);
            reconciled.push(converted);
        }
        tx.commit().await.map_err(failure::<AgentsError>(
            self.database.path(),
            t!(OPERATION_RECONCILE_CHILDREN).to_string(),
        ))?;
        Ok(reconciled)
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
            disposition: row.disposition.into(),
            state: row.state.into(),
            model: row.model,
            native_session_id: row.native_session_id,
            attempt: row.attempt.max(1) as u32,
            failure_reason: row.failure_reason,
            resumable: row.resumable,
            created_at: row.created_at_ms,
            started_at: row.started_at_ms,
            ended_at: row.ended_at_ms,
        })
    }
}
