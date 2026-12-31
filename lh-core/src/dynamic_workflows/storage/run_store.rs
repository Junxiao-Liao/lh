use rust_i18n::t;

use super::{
    agent_store::DynamicWorkflowAgentRecord,
    orm::{DynamicWorkflowOriginRow, DynamicWorkflowRunRow, DynamicWorkflowRunStateRow},
};
use crate::{
    dynamic_workflows::{
        error::DynamicWorkflowsError,
        script::DynamicWorkflowOrigin,
        strings::{
            OPERATION_READ_RUN, OPERATION_RECONCILE_RUNS, OPERATION_RECORD_RUN,
            OPERATION_UPDATE_RUN,
        },
    },
    session_events::{DynamicWorkflowRunId, DynamicWorkflowRunState},
    store::{SessionDatabase, TimestampMs, failure},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DynamicWorkflowRunRecord {
    pub run_id: DynamicWorkflowRunId,
    pub name: String,
    pub origin: DynamicWorkflowOrigin,
    pub script: String,
    pub script_changed_at: Option<TimestampMs>,
    pub arguments: String,
    pub backend: Option<String>,
    pub budget_tokens: Option<u64>,
    pub state: DynamicWorkflowRunState,
    pub result: Option<String>,
    pub created_at: TimestampMs,
    pub ended_at: Option<TimestampMs>,
}

#[derive(Clone)]
pub(crate) struct DynamicWorkflowStore {
    pub(super) database: SessionDatabase,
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
            script_changed_at_ms: record.script_changed_at,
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
        .map_err(self.failed(OPERATION_RECORD_RUN))?;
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
            .map_err(self.failed(OPERATION_READ_RUN))?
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
            .map_err(self.failed(OPERATION_UPDATE_RUN))?;
        Ok(())
    }

    pub(crate) async fn runs(
        &self,
    ) -> Result<Vec<DynamicWorkflowRunRecord>, DynamicWorkflowsError> {
        let mut db = self.database.db();
        let mut records = DynamicWorkflowRunRow::all()
            .exec(&mut db)
            .await
            .map_err(self.failed(OPERATION_READ_RUN))?
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<Vec<DynamicWorkflowRunRecord>, _>>()?;
        records.sort_by_key(|record| std::cmp::Reverse(record.created_at.0));
        Ok(records)
    }

    pub(crate) async fn correct_script(
        &self,
        run_id: &DynamicWorkflowRunId,
        script: &str,
        now: TimestampMs,
    ) -> Result<(), DynamicWorkflowsError> {
        let mut db = self.database.db();
        DynamicWorkflowRunRow::filter_by_run_id(run_id.as_str())
            .update()
            .origin(DynamicWorkflowOriginRow::Model)
            .script(script.to_owned())
            .script_changed_at_ms(Some(now))
            .exec(&mut db)
            .await
            .map_err(self.failed(OPERATION_UPDATE_RUN))
    }

    pub(crate) async fn restart_run(
        &self,
        run_id: &DynamicWorkflowRunId,
        budget_tokens: Option<u64>,
        started_at: TimestampMs,
    ) -> Result<(), DynamicWorkflowsError> {
        let mut db = self.database.db();
        DynamicWorkflowRunRow::filter_by_run_id(run_id.as_str())
            .update()
            .state(DynamicWorkflowRunStateRow::Running)
            .created_at_ms(started_at)
            .result(None)
            .ended_at_ms(None)
            .budget_tokens(budget_tokens.map(|value| value as i64))
            .exec(&mut db)
            .await
            .map_err(self.failed(OPERATION_UPDATE_RUN))
    }

    pub(crate) async fn reconcile_interrupted(&self) -> Result<(), DynamicWorkflowsError> {
        let running = {
            let mut db = self.database.db();
            DynamicWorkflowRunRow::filter_by_state(DynamicWorkflowRunStateRow::Running)
                .exec(&mut db)
                .await
                .map_err(self.failed(OPERATION_RECONCILE_RUNS))?
        };
        for row in running {
            let run_id = DynamicWorkflowRunId::new(row.run_id)?;
            let last_seen = last_known_moment(row.created_at_ms, &self.agents(&run_id).await?);
            self.end_unfinished_agents(&run_id, last_seen).await?;
            self.set_run_state(
                &run_id,
                DynamicWorkflowRunState::Interrupted,
                None,
                Some(last_seen),
            )
            .await?;
        }
        Ok(())
    }

    pub(super) fn failed(
        &self,
        operation: &str,
    ) -> impl FnOnce(toasty::Error) -> DynamicWorkflowsError {
        failure::<DynamicWorkflowsError>(self.database.path(), t!(operation).to_string())
    }
}

fn last_known_moment(
    started_at: TimestampMs,
    agents: &[DynamicWorkflowAgentRecord],
) -> TimestampMs {
    agents
        .iter()
        .flat_map(|agent| [Some(agent.created_at), agent.started_at, agent.ended_at])
        .flatten()
        .fold(started_at, |latest, moment| {
            TimestampMs(latest.0.max(moment.0))
        })
}

impl TryFrom<DynamicWorkflowRunRow> for DynamicWorkflowRunRecord {
    type Error = DynamicWorkflowsError;

    fn try_from(row: DynamicWorkflowRunRow) -> Result<Self, Self::Error> {
        Ok(Self {
            run_id: DynamicWorkflowRunId::new(row.run_id)?,
            name: row.name,
            origin: row.origin.into(),
            script: row.script,
            script_changed_at: row.script_changed_at_ms,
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
