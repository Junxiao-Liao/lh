use rust_i18n::t;

use super::{
    error::WorkflowsError,
    orm::{WorkflowChildRow, WorkflowRunRow},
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

/// The durable record of one workflow run: script, arguments, budget and
/// outcome, kept for audit and replay resume.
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

/// One child start in a run. The digest covers everything that fixes the
/// child's request: agent, prompt, model and schema.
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
            origin: record.origin.as_str(),
            script: record.script.as_str(),
            arguments: record.arguments.as_str(),
            backend: record.backend.clone(),
            budget_tokens: record.budget_tokens.map(|value| value as i64),
            state: record.state.as_str(),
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
            .state(state.as_str())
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

    /// Records a child start, replacing any earlier row at the same start
    /// order: a resume that re-runs a child keeps one canonical row per slot.
    pub async fn record_child(&self, record: &WorkflowChildRecord) -> Result<(), WorkflowsError> {
        let mut db = self.database.db();
        let rows = WorkflowChildRow::all()
            .exec(&mut db)
            .await
            .map_err(failure::<WorkflowsError>(
                self.database.path(),
                t!(OPERATION_LIST_CHILDREN).to_string(),
            ))?;
        if let Some(row) = rows.into_iter().find(|row| {
            row.run_id == record.run_id.as_str() && row.start_order == record.start_order
        }) {
            WorkflowChildRow::filter_by_child_seq(row.child_seq)
                .update()
                .prompt_digest(record.prompt_digest.as_str())
                .child_session_id(record.child_session_id.as_str())
                .agent(record.agent.as_str())
                .label(record.label.as_str())
                .report(record.report.clone())
                .created_at_ms(record.created_at)
                .exec(&mut db)
                .await
                .map_err(failure::<WorkflowsError>(
                    self.database.path(),
                    t!(OPERATION_RECORD_CHILD).to_string(),
                ))?;
            return Ok(());
        }
        toasty::create!(WorkflowChildRow {
            run_id: record.run_id.as_str(),
            start_order: record.start_order,
            prompt_digest: record.prompt_digest.as_str(),
            child_session_id: record.child_session_id.as_str(),
            agent: record.agent.as_str(),
            label: record.label.as_str(),
            report: record.report.clone(),
            created_at_ms: record.created_at,
        })
        .exec(&mut db)
        .await
        .map_err(failure::<WorkflowsError>(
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
        let rows = WorkflowChildRow::all()
            .exec(&mut db)
            .await
            .map_err(failure::<WorkflowsError>(
                self.database.path(),
                t!(OPERATION_LIST_CHILDREN).to_string(),
            ))?;
        let Some(row) = rows
            .into_iter()
            .find(|row| row.run_id == run_id.as_str() && row.start_order == start_order)
        else {
            return Ok(());
        };
        WorkflowChildRow::filter_by_child_seq(row.child_seq)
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
        let rows = WorkflowChildRow::all()
            .exec(&mut db)
            .await
            .map_err(failure::<WorkflowsError>(
                self.database.path(),
                t!(OPERATION_LIST_CHILDREN).to_string(),
            ))?;
        let mut records: Vec<WorkflowChildRecord> = Vec::new();
        for row in rows {
            if row.run_id == run_id.as_str() {
                records.push(row.try_into()?);
            }
        }
        records.sort_by_key(|record| record.start_order);
        Ok(records)
    }

    /// A fresh owner reconciles runs left active by a dead process: the run
    /// is interrupted and stays resumable through replay.
    pub async fn reconcile_interrupted(&self, now: TimestampMs) -> Result<usize, WorkflowsError> {
        let mut db = self.database.db();
        let rows = WorkflowRunRow::all()
            .exec(&mut db)
            .await
            .map_err(failure::<WorkflowsError>(
                self.database.path(),
                t!(OPERATION_RECONCILE_RUNS).to_string(),
            ))?;
        let mut count = 0;
        for row in rows {
            let record: WorkflowRunRecord = row.try_into()?;
            if record.state == WorkflowRunState::Running {
                self.set_run_state(
                    &record.run_id,
                    WorkflowRunState::Interrupted,
                    record.result.as_deref(),
                    Some(now),
                )
                .await?;
                count += 1;
            }
        }
        Ok(count)
    }
}

impl TryFrom<WorkflowRunRow> for WorkflowRunRecord {
    type Error = WorkflowsError;

    fn try_from(row: WorkflowRunRow) -> Result<Self, Self::Error> {
        Ok(Self {
            run_id: WorkflowRunId::new(row.run_id)?,
            name: row.name,
            origin: WorkflowOrigin::parse(&row.origin).ok_or_else(|| {
                WorkflowsError::InvalidOrigin {
                    value: row.origin.clone(),
                }
            })?,
            script: row.script,
            arguments: row.arguments,
            backend: row.backend,
            budget_tokens: row.budget_tokens.map(|value| value as u64),
            state: WorkflowRunState::parse(&row.state).ok_or_else(|| {
                WorkflowsError::InvalidState {
                    value: row.state.clone(),
                }
            })?,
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