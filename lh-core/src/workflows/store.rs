use rust_i18n::t;

use super::{
    error::WorkflowsError,
    orm::{WorkflowChildRow, WorkflowOriginRow, WorkflowRunRow, WorkflowRunStateRow},
    script::WorkflowOrigin,
    strings::{
        OPERATION_LIST_CHILDREN, OPERATION_READ_RUN, OPERATION_RECONCILE_RUNS,
        OPERATION_RECORD_CHILD, OPERATION_RECORD_RUN, OPERATION_UPDATE_RUN,
    },
};
use crate::{
    session_events::{WorkflowRunId, WorkflowRunState},
    store::{SessionDatabase, SessionId, TimestampMs, failure},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowRunRecord {
    pub run_id: WorkflowRunId,
    pub name: String,
    pub origin: WorkflowOrigin,
    pub script: String,
    pub arguments: String,
    pub backend: Option<String>,
    pub budget_tokens: Option<u64>,
    pub state: WorkflowRunState,
    pub result: Option<String>,
    pub created_at: TimestampMs,
    pub ended_at: Option<TimestampMs>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowChildRecord {
    pub run_id: WorkflowRunId,
    pub start_order: i64,
    pub prompt_digest: String,
    pub child_session_id: SessionId,
    pub agent: String,
    pub label: String,
    pub report: Option<String>,
    pub created_at: TimestampMs,
}

#[derive(Clone)]
pub struct WorkflowStore {
    database: SessionDatabase,
}

impl WorkflowStore {
    pub fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub async fn record_run(&self, record: &WorkflowRunRecord) -> Result<(), WorkflowsError> {
        let mut db = self.database.db();
        toasty::create!(WorkflowRunRow {
            run_id: record.run_id.as_str(),
            name: record.name.as_str(),
            origin: WorkflowOriginRow::from(record.origin),
            script: record.script.as_str(),
            arguments: record.arguments.as_str(),
            backend: record.backend.clone(),
            budget_tokens: record.budget_tokens.map(|value| value as i64),
            state: WorkflowRunStateRow::from(record.state),
            result: record.result.clone(),
            created_at_ms: record.created_at,
            ended_at_ms: record.ended_at,
        })
        .exec(&mut db)
        .await
        .map_err(failure::<WorkflowsError>(
            self.database.path(),
            t!(OPERATION_RECORD_RUN).to_string(),
        ))?;
        Ok(())
    }

    pub async fn run(
        &self,
        run_id: &WorkflowRunId,
    ) -> Result<Option<WorkflowRunRecord>, WorkflowsError> {
        let mut db = self.database.db();
        let row = WorkflowRunRow::filter_by_run_id(run_id.as_str())
            .exec(&mut db)
            .await
            .map_err(failure::<WorkflowsError>(
                self.database.path(),
                t!(OPERATION_READ_RUN).to_string(),
            ))?
            .into_iter()
            .next();
        row.map(TryInto::try_into).transpose()
    }

    pub async fn set_run_state(
        &self,
        run_id: &WorkflowRunId,
        state: WorkflowRunState,
        result: Option<&str>,
        ended_at: Option<TimestampMs>,
    ) -> Result<(), WorkflowsError> {
        let mut db = self.database.db();
        WorkflowRunRow::filter_by_run_id(run_id.as_str())
            .update()
            .state(WorkflowRunStateRow::from(state))
            .result(result.map(str::to_owned))
            .ended_at_ms(ended_at)
            .exec(&mut db)
            .await
            .map_err(failure::<WorkflowsError>(
                self.database.path(),
                t!(OPERATION_UPDATE_RUN).to_string(),
            ))?;
        Ok(())
    }

    pub async fn record_child(&self, record: &WorkflowChildRecord) -> Result<(), WorkflowsError> {
        let mut db = self.database.db();
        let mut tx = db.transaction().await.map_err(failure::<WorkflowsError>(
            self.database.path(),
            t!(OPERATION_RECORD_CHILD).to_string(),
        ))?;
        let runs = WorkflowRunRow::filter_by_run_id(record.run_id.as_str())
            .exec(&mut tx)
            .await
            .map_err(failure::<WorkflowsError>(
                self.database.path(),
                t!(OPERATION_READ_RUN).to_string(),
            ))?;
        if runs.is_empty() {
            return Err(WorkflowsError::RunNotFound {
                run_id: record.run_id.as_str().to_owned(),
            });
        }
        WorkflowChildRow::upsert_by_run_id_and_start_order(
            record.run_id.as_str(),
            record.start_order,
        )
        .prompt_digest(record.prompt_digest.as_str())
        .child_session_id(record.child_session_id.as_str())
        .agent(record.agent.as_str())
        .label(record.label.as_str())
        .report(record.report.clone())
        .created_at_ms(record.created_at)
        .exec(&mut tx)
        .await
        .map_err(failure::<WorkflowsError>(
            self.database.path(),
            t!(OPERATION_RECORD_CHILD).to_string(),
        ))?;
        tx.commit().await.map_err(failure::<WorkflowsError>(
            self.database.path(),
            t!(OPERATION_RECORD_CHILD).to_string(),
        ))?;
        Ok(())
    }

    pub async fn set_child_report(
        &self,
        run_id: &WorkflowRunId,
        start_order: i64,
        report: &str,
    ) -> Result<(), WorkflowsError> {
        let mut db = self.database.db();
        WorkflowChildRow::filter_by_run_id_and_start_order(run_id.as_str(), start_order)
            .update()
            .report(Some(report.to_owned()))
            .exec(&mut db)
            .await
            .map_err(failure::<WorkflowsError>(
                self.database.path(),
                t!(OPERATION_RECORD_CHILD).to_string(),
            ))?;
        Ok(())
    }

    pub async fn children(
        &self,
        run_id: &WorkflowRunId,
    ) -> Result<Vec<WorkflowChildRecord>, WorkflowsError> {
        let mut db = self.database.db();
        let rows = WorkflowChildRow::filter_by_run_id(run_id.as_str())
            .exec(&mut db)
            .await
            .map_err(failure::<WorkflowsError>(
                self.database.path(),
                t!(OPERATION_LIST_CHILDREN).to_string(),
            ))?;
        let mut records: Vec<WorkflowChildRecord> = Vec::with_capacity(rows.len());
        for row in rows {
            records.push(row.try_into()?);
        }
        records.sort_by_key(|record| record.start_order);
        Ok(records)
    }

    pub async fn reconcile_interrupted(&self, now: TimestampMs) -> Result<usize, WorkflowsError> {
        let mut db = self.database.db();
        let rows = WorkflowRunRow::filter_by_state(WorkflowRunStateRow::Running)
            .exec(&mut db)
            .await
            .map_err(failure::<WorkflowsError>(
                self.database.path(),
                t!(OPERATION_RECONCILE_RUNS).to_string(),
            ))?;
        if rows.is_empty() {
            return Ok(0);
        }
        let mut tx = db.transaction().await.map_err(failure::<WorkflowsError>(
            self.database.path(),
            t!(OPERATION_RECONCILE_RUNS).to_string(),
        ))?;
        let mut count = 0;
        for row in rows {
            WorkflowRunRow::filter_by_run_id(row.run_id.as_str())
                .update()
                .state(WorkflowRunStateRow::Interrupted)
                .ended_at_ms(Some(now))
                .exec(&mut tx)
                .await
                .map_err(failure::<WorkflowsError>(
                    self.database.path(),
                    t!(OPERATION_RECONCILE_RUNS).to_string(),
                ))?;
            count += 1;
        }
        tx.commit().await.map_err(failure::<WorkflowsError>(
            self.database.path(),
            t!(OPERATION_RECONCILE_RUNS).to_string(),
        ))?;
        Ok(count)
    }
}

impl TryFrom<WorkflowRunRow> for WorkflowRunRecord {
    type Error = WorkflowsError;

    fn try_from(row: WorkflowRunRow) -> Result<Self, Self::Error> {
        Ok(Self {
            run_id: WorkflowRunId::new(row.run_id)?,
            name: row.name,
            origin: row.origin.into(),
            script: row.script,
            arguments: row.arguments,
            backend: row.backend,
            budget_tokens: row.budget_tokens.map(|value| value as u64),
            state: row.state.into(),
            result: row.result,
            created_at: row.created_at_ms,
            ended_at: row.ended_at_ms,
        })
    }
}

impl TryFrom<WorkflowChildRow> for WorkflowChildRecord {
    type Error = WorkflowsError;

    fn try_from(row: WorkflowChildRow) -> Result<Self, Self::Error> {
        Ok(Self {
            run_id: WorkflowRunId::new(row.run_id)?,
            start_order: row.start_order,
            prompt_digest: row.prompt_digest,
            child_session_id: SessionId::new(row.child_session_id)?,
            agent: row.agent,
            label: row.label,
            report: row.report,
            created_at: row.created_at_ms,
        })
    }
}
