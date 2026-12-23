use rust_i18n::t;

use super::{
    error::DynamicWorkflowsError,
    orm::{
        DynamicWorkflowChildRow, DynamicWorkflowOriginRow, DynamicWorkflowRunRow,
        DynamicWorkflowRunStateRow,
    },
    script::DynamicWorkflowOrigin,
    strings::{
        OPERATION_LIST_CHILDREN, OPERATION_READ_RUN, OPERATION_RECONCILE_RUNS,
        OPERATION_RECORD_CHILD, OPERATION_RECORD_RUN, OPERATION_UPDATE_RUN,
    },
};
use crate::{
    session_events::{DynamicWorkflowRunId, DynamicWorkflowRunState},
    store::{SessionDatabase, SessionId, TimestampMs, begin_write_tx, failure},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DynamicWorkflowRunRecord {
    pub run_id: DynamicWorkflowRunId,
    pub name: String,
    pub origin: DynamicWorkflowOrigin,
    pub script: String,
    pub arguments: String,
    pub backend: Option<String>,
    pub budget_tokens: Option<u64>,
    pub state: DynamicWorkflowRunState,
    pub result: Option<String>,
    pub created_at: TimestampMs,
    pub ended_at: Option<TimestampMs>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DynamicWorkflowChildRecord {
    pub run_id: DynamicWorkflowRunId,
    pub start_order: i64,
    pub prompt_digest: String,
    pub child_session_id: SessionId,
    pub agent: String,
    pub label: String,
    pub report: Option<String>,
    pub created_at: TimestampMs,
}

#[derive(Clone)]
pub(crate) struct DynamicWorkflowStore {
    database: SessionDatabase,
}

impl DynamicWorkflowStore {
    pub(crate) fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub(crate) async fn record_run(
        &self,
        record: &DynamicWorkflowRunRecord,
    ) -> Result<(), DynamicWorkflowsError> {
        let mut db = self.database.db();
        toasty::create!(DynamicWorkflowRunRow {
            run_id: record.run_id.as_str(),
            name: record.name.as_str(),
            origin: DynamicWorkflowOriginRow::from(record.origin),
            script: record.script.as_str(),
            arguments: record.arguments.as_str(),
            backend: record.backend.clone(),
            budget_tokens: record.budget_tokens.map(|value| value as i64),
            state: DynamicWorkflowRunStateRow::from(record.state),
            result: record.result.clone(),
            created_at_ms: record.created_at,
            ended_at_ms: record.ended_at,
        })
        .exec(&mut db)
        .await
        .map_err(failure::<DynamicWorkflowsError>(
            self.database.path(),
            t!(OPERATION_RECORD_RUN).to_string(),
        ))?;
        Ok(())
    }

    pub(crate) async fn run(
        &self,
        run_id: &DynamicWorkflowRunId,
    ) -> Result<Option<DynamicWorkflowRunRecord>, DynamicWorkflowsError> {
        let mut db = self.database.db();
        let row = DynamicWorkflowRunRow::filter_by_run_id(run_id.as_str())
            .exec(&mut db)
            .await
            .map_err(failure::<DynamicWorkflowsError>(
                self.database.path(),
                t!(OPERATION_READ_RUN).to_string(),
            ))?
            .into_iter()
            .next();
        row.map(TryInto::try_into).transpose()
    }

    pub(crate) async fn set_run_state(
        &self,
        run_id: &DynamicWorkflowRunId,
        state: DynamicWorkflowRunState,
        result: Option<&str>,
        ended_at: Option<TimestampMs>,
    ) -> Result<(), DynamicWorkflowsError> {
        let mut db = self.database.db();
        DynamicWorkflowRunRow::filter_by_run_id(run_id.as_str())
            .update()
            .state(DynamicWorkflowRunStateRow::from(state))
            .result(result.map(str::to_owned))
            .ended_at_ms(ended_at)
            .exec(&mut db)
            .await
            .map_err(failure::<DynamicWorkflowsError>(
                self.database.path(),
                t!(OPERATION_UPDATE_RUN).to_string(),
            ))?;
        Ok(())
    }

    pub(crate) async fn record_child(
        &self,
        record: &DynamicWorkflowChildRecord,
    ) -> Result<(), DynamicWorkflowsError> {
        let mut db = self.database.db();
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<DynamicWorkflowsError>(
                self.database.path(),
                t!(OPERATION_RECORD_CHILD).to_string(),
            ))?;
        let runs = DynamicWorkflowRunRow::filter_by_run_id(record.run_id.as_str())
            .exec(&mut tx)
            .await
            .map_err(failure::<DynamicWorkflowsError>(
                self.database.path(),
                t!(OPERATION_READ_RUN).to_string(),
            ))?;
        if runs.is_empty() {
            return Err(DynamicWorkflowsError::RunNotFound {
                run_id: record.run_id.as_str().to_owned(),
            });
        }
        DynamicWorkflowChildRow::upsert_by_run_id_and_start_order(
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
        .map_err(failure::<DynamicWorkflowsError>(
            self.database.path(),
            t!(OPERATION_RECORD_CHILD).to_string(),
        ))?;
        tx.commit().await.map_err(failure::<DynamicWorkflowsError>(
            self.database.path(),
            t!(OPERATION_RECORD_CHILD).to_string(),
        ))?;
        Ok(())
    }

    pub(crate) async fn set_child_report(
        &self,
        run_id: &DynamicWorkflowRunId,
        start_order: i64,
        report: &str,
    ) -> Result<(), DynamicWorkflowsError> {
        let mut db = self.database.db();
        DynamicWorkflowChildRow::filter_by_run_id_and_start_order(run_id.as_str(), start_order)
            .update()
            .report(Some(report.to_owned()))
            .exec(&mut db)
            .await
            .map_err(failure::<DynamicWorkflowsError>(
                self.database.path(),
                t!(OPERATION_RECORD_CHILD).to_string(),
            ))?;
        Ok(())
    }

    pub(crate) async fn children(
        &self,
        run_id: &DynamicWorkflowRunId,
    ) -> Result<Vec<DynamicWorkflowChildRecord>, DynamicWorkflowsError> {
        let mut db = self.database.db();
        let rows = DynamicWorkflowChildRow::filter_by_run_id(run_id.as_str())
            .exec(&mut db)
            .await
            .map_err(failure::<DynamicWorkflowsError>(
                self.database.path(),
                t!(OPERATION_LIST_CHILDREN).to_string(),
            ))?;
        let mut records: Vec<DynamicWorkflowChildRecord> = Vec::with_capacity(rows.len());
        for row in rows {
            records.push(row.try_into()?);
        }
        records.sort_by_key(|record| record.start_order);
        Ok(records)
    }

    pub(crate) async fn reconcile_interrupted(
        &self,
        now: TimestampMs,
    ) -> Result<usize, DynamicWorkflowsError> {
        let mut db = self.database.db();
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<DynamicWorkflowsError>(
                self.database.path(),
                t!(OPERATION_RECONCILE_RUNS).to_string(),
            ))?;
        let rows = DynamicWorkflowRunRow::filter_by_state(DynamicWorkflowRunStateRow::Running)
            .exec(&mut tx)
            .await
            .map_err(failure::<DynamicWorkflowsError>(
                self.database.path(),
                t!(OPERATION_RECONCILE_RUNS).to_string(),
            ))?;
        if rows.is_empty() {
            tx.commit().await.map_err(failure::<DynamicWorkflowsError>(
                self.database.path(),
                t!(OPERATION_RECONCILE_RUNS).to_string(),
            ))?;
            return Ok(0);
        }
        let mut count = 0;
        for row in rows {
            DynamicWorkflowRunRow::filter_by_run_id(row.run_id.as_str())
                .update()
                .state(DynamicWorkflowRunStateRow::Interrupted)
                .ended_at_ms(Some(now))
                .exec(&mut tx)
                .await
                .map_err(failure::<DynamicWorkflowsError>(
                    self.database.path(),
                    t!(OPERATION_RECONCILE_RUNS).to_string(),
                ))?;
            count += 1;
        }
        tx.commit().await.map_err(failure::<DynamicWorkflowsError>(
            self.database.path(),
            t!(OPERATION_RECONCILE_RUNS).to_string(),
        ))?;
        Ok(count)
    }
}

impl TryFrom<DynamicWorkflowRunRow> for DynamicWorkflowRunRecord {
    type Error = DynamicWorkflowsError;

    fn try_from(row: DynamicWorkflowRunRow) -> Result<Self, Self::Error> {
        Ok(Self {
            run_id: DynamicWorkflowRunId::new(row.run_id)?,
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

impl TryFrom<DynamicWorkflowChildRow> for DynamicWorkflowChildRecord {
    type Error = DynamicWorkflowsError;

    fn try_from(row: DynamicWorkflowChildRow) -> Result<Self, Self::Error> {
        Ok(Self {
            run_id: DynamicWorkflowRunId::new(row.run_id)?,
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
